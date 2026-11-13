//! The game's frame effects for the vanilla path (#358, #32), from its own `.ffx.xml` files (DAOLib #292, core's
//! `ffx::Read`; dev/FRAME_EFFECTS.md): which effects run, in what order, with what resources and parameters. frame_draw.rs
//! draws what this plans each frame, its shaders the ported semantics.
//!
//! - **A program** (`Program`) is an effect's file made ready: its float and vector resources, its targets, and its
//!   `EndFrame` stage as steps: a copy, or a draw of a material's semantic into a surface.
//! - **The three lists** (`FrameEffects`), run in this order at the program's `trigger endframe` (TriggerEvent 0x00456E70):
//!   the manager 0x00C1EAB0, what materials name and effects require (`requires`, queued by 0x00457AA0 and added by
//!   0x004578D0 at 0x004574DF: da_distortion, named by DistortionMaskDiffuse.mat, one of the materials the renderer loads at
//!   its start, and through it da_copybackbuffer, so the back buffer's copy is fresh on every area), the area's own list (`area+0x5F4`, the `.arl`'s), then the manager 0x00C1EAC4, what the game
//!   switches on itself (the GUI's blur 0x0064C630, a conversation's and a cut's da_dof). So da_dof and da_blurdesaturate run
//!   after the area's da_hsvmatrix, whatever their layers.
//! - **Each list is sorted by layer** with the game's sort (0x00456900): ties come out reversed, so an `.arl`'s da_bloom and
//!   da_fade draw da_fade first, as a frame capture of the Fade saw (#206).
//! - **An effect runs** (0x00456C10, 0x004600B0) when available or the frame effects are on (byte 0x00C1E8B5,
//!   VideoOptions.EnableFrameBufferEffects), it is enabled, and its `minlod` is not above the detail setting (0x00BF22C8).
//! - **Its values**: a float set from an `.arl` is not clamped (LoadFBEffectFromGFF 0x00457DF0 calls SetValue 0x0045ED90, as the engine's
//!   own sets do); only a file's own `value` is, by a range written before it (SetAttribute 0x0045DDE0). `effect_time` counts real seconds since the effect was switched on, unclamped (0x0045EEE0).
//!   An area made current eases its effects' floats from the old area's same-named ones over 2 s (0x0067E392,
//!   BlendValuesFrom 0x00456EE0, 0x00AE1998; the ramp 0x0045E0C0, 0x0045F080), and a ramp moves only while its effect runs.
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
//! INFERRED (#169): an effect required stays on once loaded (nothing Paragon runs disables its dependents, 0x0045FAE0);
//! a target's size follows the window where the game bakes `.width` at parse (whether a resize parses again is unread;
//! frame_draw.rs); an instance of a cut or a conversation is sorted as it is added, where only the GUI blur's Add
//! (0x0064C9FE) was read to pass the sort; the blur is switched off (ScreenFade mode 2, GUIBookback::Close 0x007170A5) 1 s into its fade-out, when it draws nothing.

use crate::render::frame_draw::{Input, SEMANTICS};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use daolib_sys::{
    AreaGrade, BindSubject, FrameEffect, FrameEffectEvent, FrameEffectFile, FrameEffectInstruction,
    FrameEffectResourceKind, Index,
};
use paragon_core::frame_effects::RenderTarget;
pub(crate) use paragon_core::frame_effects::{
    Runtime, engine_value, fb_eclipse_resource_set_attribute, float_default, parse_size, sort_by_layer,
};
use paragon_core::frame_target::{self, Created, SharedTargets};
use std::collections::HashMap;
use std::sync::Arc;

/// The least difference that starts a ramp (0x0045EDC0).
const RAMP_LEAST: f32 = 1e-6;
/// 0x00AE1998: the seconds an area's effects ease from the area before's.
const AREA_BLEND_SECONDS: f32 = 2.0;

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

/// A surface a step draws to or copies.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Surface {
    BackBuffer,
    Target(Arc<str>),
}

/// A texture a draw reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Texture {
    None,
    Target(Arc<str>),
    SaturateMask,
    EffectMask,
    Curve,
}

/// Where a parameter takes its value from when its filter runs (the assignment parser 0x00460590).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    Literal(f32),
    Float(usize),
    Vector(usize),
    Runtime(Runtime),
    TargetSize(Arc<str>, bool),
}

/// A filter's `run`: a semantic drawn over the full-screen quad (FBIRunSemantic 0x0045D890).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Draw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<Source>,
}

/// A step of an effect's `EndFrame` stage.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Copy { source: Surface, destination: Surface },
    Draw(Draw),
}

/// A render target an effect names, sized by its attributes: a shared one is shared by name between effects
/// (0x00458E50), any other is each instance's own (FBRenderTargetResource::Create 0x00461C00).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TargetSize {
    pub name: Arc<str>,
    pub width: String,
    pub height: String,
    /// `shared="true"`, either word in any case (flag 0x10, ParseAttribute 0x00461640).
    pub shared: bool,
    /// Whether the target makes a texture of its own: it gives a `format`, or a `depth` other than `backbuffer` (flags 1
    /// and 2, ParseAttribute 0x00461640, tested by Create 0x00461C00 at 0x00461C5E).
    pub own_texture: bool,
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

/// A load's own copy of a program read. The engine reads the file anew at each load (LoadEffectFile 0x0045F1D0 makes a
/// builder each time, 0x0045F28C), so FBRenderTargetResource::Create 0x00461C00 runs for each load's own resources: a
/// shared target is the one registered under its name at the file's reading (adopted at 0x00461C54), and an unshared
/// one, never registered (0x00461DC6), makes a texture of its own (0x00461D03), which only that load's instance draws
/// into and reads. The copy has each unshared target renamed to its own texture's name throughout.
fn loaded(program: Arc<Program>, shared_targets: &mut SharedTargets) -> Arc<Program> {
    if program.targets.iter().all(|t| t.shared) {
        return program;
    }
    let mut own = Arc::unwrap_or_clone(program);
    let mut renamed: HashMap<Arc<str>, Arc<str>> = HashMap::new();
    for target in own.targets.iter().filter(|t| !t.shared) {
        let created = shared_targets.fb_render_target_resource_create(&frame_target::RenderTarget {
            name: &target.name,
            shared: target.shared,
            own_texture: target.own_texture,
        });
        if let Created::Made(texture) = created {
            renamed.insert(target.name.clone(), texture.into());
        }
    }
    let rename = |name: &mut Arc<str>| {
        if let Some(to) = renamed.get(name) {
            *name = to.clone();
        }
    };
    let surface = |s: &mut Surface| {
        if let Surface::Target(name) = s {
            rename(name);
        }
    };
    for target in &mut own.targets {
        rename(&mut target.name);
    }
    for step in &mut own.steps {
        match step {
            Step::Copy { source, destination } => {
                surface(source);
                surface(destination);
            }
            Step::Draw(draw) => {
                surface(&mut draw.into);
                for input in &mut draw.inputs {
                    if let Texture::Target(name) = input {
                        rename(name);
                    }
                }
                for value in &mut draw.values {
                    if let Source::TargetSize(name, _) = value {
                        rename(name);
                    }
                }
            }
        }
    }
    Arc::new(own)
}

#[derive(Clone, Debug)]
struct FloatResource {
    name: String,
    value: f32,
}

/// An effect's file made ready.
#[derive(Clone, Debug)]
pub(crate) struct Program {
    pub id: String,
    layer: i32,
    min_lod: i32,
    available: bool,
    floats: Vec<FloatResource>,
    vectors: Vec<(String, Vec4)>,
    requires: Vec<String>,
    pub targets: Vec<TargetSize>,
    pub steps: Vec<Step>,
}

/// A float's linear ramp (0x0045E0C0, 0x0045F080).
#[derive(Clone, Copy, Debug)]
struct Ramp {
    from: f32,
    duration: f32,
    elapsed: f32,
}

impl Ramp {
    /// FloatRamp::Advance 0x0045F080: while the time is short of the duration, `dt` is added and held at the duration
    /// (0x0045F0B7); the ramp ends once the time over the duration is 1 or more (0x0045F0DB). A ramp not running forward
    /// (no duration, or its time not short of it) is left. Whether it still runs.
    fn advance(&mut self, dt: f32) -> bool {
        let short = self.duration > 0.0 && self.elapsed < self.duration;
        if !short {
            return true;
        }
        self.elapsed += dt;
        if self.duration < self.elapsed {
            self.elapsed = self.duration;
        }
        // An unordered time keeps it running (0x0045F0DB's parity jump).
        matches!(
            (self.elapsed / self.duration).partial_cmp(&1.0),
            Some(std::cmp::Ordering::Less) | None
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct Float {
    value: f32,
    ramp: Option<Ramp>,
}

impl Float {
    /// GetValue 0x0045EDB0: the ramp's value while one runs.
    fn get_value(&self) -> f32 {
        match self.ramp {
            Some(r) => r.from + (self.value - r.from) * (r.elapsed / r.duration).min(1.0),
            None => self.value,
        }
    }
}

/// Who holds an instance in the last list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Game,
    Book,
    Dialogue,
    Cut(usize, usize),
}

/// An effect in a list: its values live, as a `FrameBufferEffect` holds them.
#[derive(Debug)]
pub(crate) struct Instance {
    pub program: Arc<Program>,
    floats: Vec<Float>,
    vectors: Vec<Vec4>,
    enabled: bool,
    /// `effect_time`.
    time: f32,
    owner: Owner,
}

impl Instance {
    fn new(program: Arc<Program>, owner: Owner) -> Self {
        Self {
            floats: program
                .floats
                .iter()
                .map(|f| Float {
                    value: f.value,
                    ramp: None,
                })
                .collect(),
            vectors: program.vectors.iter().map(|(_, v)| *v).collect(),
            program,
            enabled: true,
            time: 0.0,
            owner,
        }
    }

    fn float_at(&self, name: &str) -> Option<usize> {
        self.program.floats.iter().position(|f| f.name == name)
    }

    /// SetValue 0x0045ED90, by SetFloatParameter 0x0045E5D0's exact lookup: at once, no clamp, a ramp stopped. A runtime
    /// `Time` is written directly (kind 5 at +0x30, ScreenFade 0x0064C420's and the cut's).
    fn set_value(&mut self, name: &str, value: f32) {
        if let Some(at) = self.float_at(name) {
            self.floats[at] = Float { value, ramp: None };
        } else if name == "Time" {
            self.time = value;
        }
    }

    /// An `.arl`'s value (LoadFBEffectFromGFF 0x00457DF0 calls SetValue 0x0045ED90): as given, no clamp to the file's range;
    /// only a file's own `value` attribute is clamped (SetAttribute 0x0045DDE0, see `float_default`).
    fn set_from_layout(&mut self, name: &str, value: f32) {
        if let Some(at) = self
            .program
            .floats
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(name))
        {
            self.floats[at] = Float { value, ramp: None };
        }
    }

    fn get(&self, name: &str) -> f32 {
        self.float_at(name).map_or(0.0, |at| self.floats[at].get_value())
    }

    /// FBFloat32Resource::BlendFrom 0x0045EDC0 (FrameBufferEffect::BlendFrom 0x0045F8A0 walks the resources): from the other's current value to this one's, where they differ.
    fn blend_from(&mut self, other: &Instance, duration: f32) {
        for (at, resource) in self.program.floats.iter().enumerate() {
            let Some(there) = other.float_at(&resource.name) else {
                continue;
            };
            let from = other.floats[there].get_value();
            if (from - self.floats[at].value).abs() > RAMP_LEAST {
                // FloatRamp::Begin 0x0045E0C0: it runs only for a duration above 0 (0x0045E0E5); else it stops at its
                // end, the value.
                self.floats[at].ramp = (duration > 0.0).then_some(Ramp {
                    from,
                    duration,
                    elapsed: 0.0,
                });
            }
        }
    }
}

/// An AFBE action's effect this frame (0x007D4500): its parameters at this frame's time, and whether its actor enables it.
#[derive(Clone, Debug, Default)]
pub struct CutEffect {
    pub actor: usize,
    pub action: usize,
    pub effect: String,
    pub enabled: bool,
    pub floats: Vec<(String, f32)>,
    /// A vector parameter's element.
    pub vectors: Vec<(String, usize, f32)>,
}

/// `FrameBufferEffects::BlendValuesFrom` 0x00456EE0: each effect of the list, in order, eases its floats over `t` from the
/// effect `FrameBufferEffects::Find` 0x00456CA0 gives in the other list (the first whose name equals its own without
/// regard to case); an effect the other list lacks is left as it is. `FrameBufferEffect::BlendFrom` 0x0045F8A0 then blends
/// only when the two names are exactly equal (`std::operator==` at 0x0045F8C1), so a first match that differs in case
/// blends nothing, though an exact one follows it.
///
/// Left: the return on a null `other` (0x00456EE5), the game's state before any area's list was made current
/// (`CCArea::SelectFrameBufferEffects` 0x0067E350); here that is an empty `other`, which blends nothing either.
fn blend_values_from(list: &mut [Instance], other: &[Instance], t: f32) {
    for instance in list {
        let Some(from) = other
            .iter()
            .find(|o| o.program.id.eq_ignore_ascii_case(&instance.program.id))
        else {
            continue;
        };
        if from.program.id == instance.program.id {
            instance.blend_from(from, t);
        }
    }
}

/// ScreenFade's state +0x10 for off (`SetBlurState` 0x0064C420 mode 2).
const BLUR_OFF: u8 = 2;

/// The area's list's place among the three lists, in the order they run (0x00456E70).
const AREA_LIST: usize = 1;

/// One of the three lists, in the order they run (0x00456E70).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    First,
    Area,
    Last,
}

/// Where an instance sits: its list and its place in it.
type Slot = (List, usize);

/// `UpdateDependencies` 0x0045F870's flag bits (each tested on `BL` at 0x0045F87B, 0x0045F885 and 0x0045F891): 1 calls
/// `EnableDependencies` 0x0045F310, 2 calls `ReleaseRequirements` 0x0045FAE0, 4 calls `DetachFromRequirements` 0x0045F680.
/// `SetEnabled` 0x0045FA10 passes 1 on a rising edge (0x0045FA50) and 2 on a falling edge (0x0045FA34).
const UPDATE_ENABLE: u8 = 1;
/// See `UPDATE_ENABLE`: bit 2 (`0x02`).
const UPDATE_RELEASE: u8 = 0b10;

/// The game's frame effects: its three lists, the engine's values and the area's curve.
#[derive(Resource)]
pub struct FrameEffects {
    install: Option<Arc<Index>>,
    library: HashMap<String, Option<Arc<Program>>>,
    /// The shared targets registered by name and the count of the textures made (0x00C1EA80, 0x00C1EDAC):
    /// FBRenderTargetResource::Create 0x00461C00's.
    shared_targets: SharedTargets,
    first: Vec<Instance>,
    area: Vec<Instance>,
    last: Vec<Instance>,
    /// The detail setting (0x00BF22C8) against an effect's `minlod`.
    detail: i32,
    /// 0x00C1E8B5: the frame effects on, as the options say.
    on: bool,
    /// The area's list's own switch (`FrameBufferEffects+0x10`, the byte `Draw` 0x00456C10 tests first at 0x00456C14, for the object
    /// 0x00C1E8B0 points to: the area's, `SelectFrameBufferEffects` 0x0067E350). 1 from the constructor (0x0045730E), a cut's load
    /// stores its CutsceneEnableLevelFBEs there and its teardown a 1 (0x007E2149).
    area_enabled: bool,
    /// ApplicationTime (`g_graphics+0x40`): seconds from the start, held while paused.
    application_time: f64,
    /// FrameTime (`g_graphics+0x3C`): the last frame's real seconds, paused or not (0x0052AE8B).
    frame_time: f32,
    pub(crate) near: f32,
    /// `scene_focalplane` (g_sceneFocalPlane 0x00BF2200): the scene camera's far plane as last cached
    /// ([`cache_frame_parameters`]), kept as it was in a frame with no camera.
    pub(crate) focal_plane: f32,
    /// ScreenFade's state +0x10: 0 in, 1 out, 2 off.
    book_state: u8,
    pub(crate) curve: Handle<Image>,
    default_curve: Handle<Image>,
}

impl Default for FrameEffects {
    fn default() -> Self {
        Self {
            install: None,
            library: HashMap::new(),
            shared_targets: SharedTargets::default(),
            first: Vec::new(),
            area: Vec::new(),
            last: Vec::new(),
            detail: 2,
            on: true,
            area_enabled: true,
            application_time: 0.0,
            frame_time: 0.0,
            near: 0.15,
            focal_plane: crate::render::dof::FOCAL_PLANE,
            book_state: BLUR_OFF,
            curve: Handle::default(),
            default_curve: Handle::default(),
        }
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
                vectors.push((resource.id.clone(), Vec4::new(next(), next(), next(), next())));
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
            if let FrameEffectInstruction::TextureFromResource { parameter, resource } = line {
                if let Some(name) = target_named(resource) {
                    textures.entry(parameter.as_str()).or_insert(Texture::Target(name));
                }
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

/// A value a draw's uniform takes when the frame's size is known (frame_draw.rs).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PlannedValue {
    Literal(f32),
    Width,
    Height,
    TargetWidth(Arc<str>),
    TargetHeight(Arc<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlannedDraw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<PlannedValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PlannedStep {
    Copy { source: Surface, destination: Surface },
    Draw(PlannedDraw),
}

/// This frame's effects, for the render world.
#[derive(Resource, Clone, Debug, Default)]
pub(crate) struct FramePlan {
    pub targets: Vec<TargetSize>,
    pub steps: Vec<PlannedStep>,
    pub curve: Handle<Image>,
}

impl FrameEffects {
    /// An effect loaded by its file's name, for one instance: the file is read once and kept (`file_read`), and each load
    /// has its own unshared targets (`loaded`).
    fn program(&mut self, name: &str) -> Option<Arc<Program>> {
        let key = name.to_ascii_lowercase();
        let read = if let Some(found) = self.library.get(&key) {
            found.clone()
        } else {
            let shared_targets = &mut self.shared_targets;
            let read = self.install.as_ref().and_then(|install| {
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
            });
            self.library.insert(key, read.clone());
            read
        };
        read.map(|program| loaded(program, &mut self.shared_targets))
    }

    /// What a program requires, loaded into the first list once (0x004578D0 → 0x004574DF, re-sorted at 0x00457571), and on.
    fn load_requirements(&mut self, program: &Program) {
        for name in program.requires.clone() {
            if self.first.iter().any(|i| i.program.id.eq_ignore_ascii_case(&name)) {
                continue;
            }
            if let Some(required) = self.program(&name) {
                self.load_requirements(&required.clone());
                self.first.push(Instance::new(required, Owner::Game));
                sort_by_layer(&mut self.first, |i| i.program.layer);
            }
        }
    }

    /// A material's EffectParameter at its load (MaterialEffectParamTemp::Build 0x00509FB0): the effect it names queued
    /// into the first list if not there (0x00457AA0, 0x004578D0) and found again (0x00509FFA). Found or loaded, it is given
    /// `SetEnabled(true)` (0x0050A015): one a release had switched off rises again, and one loaded here, which starts off
    /// (the constructor 0x00461400 clears +4), is switched on by that same rising edge, so `UpdateDependencies(1)` switches
    /// back on a requirement already in the list but off.
    ///
    /// Left: the material's own parameter bound to the effect's resource (FindResource at 0x0050A00A, the switch at
    /// 0x0050A030, the +0x20 store at 0x0050A0D8, the cleared reference at 0x0050A108), which is the material's drawing
    /// state: the distortion family binds the effect's mask itself (distortion_mask.rs). The request's file field
    /// (+0x40, 0x00509FEA): `program` reads the file named after the effect. A name no file gives: the exe goes on with
    /// a null effect (0x0050A00A), and nothing is switched here.
    fn load_named_by_material(&mut self, name: &str) {
        // FindFrameBufferEffect 0x00456E60: the first list (0x00C1EAB0), by name without regard to case.
        let found = |first: &[Instance]| first.iter().position(|i| i.program.id.eq_ignore_ascii_case(name));
        if found(&self.first).is_none() {
            if let Some(program) = self.program(name) {
                self.load_requirements(&program.clone());
                let mut instance = Instance::new(program, Owner::Game);
                instance.enabled = false;
                self.first.push(instance);
                sort_by_layer(&mut self.first, |i| i.program.layer);
            }
        }
        if let Some(at) = found(&self.first) {
            self.set_enabled((List::First, at), true);
        }
    }

    /// FrameBufferEffectManager::Add 0x00457400 on the last list, with the sort: every caller that adds to it passes 1 (the
    /// blur, the colour fade, a conversation's line, a cut's action), so it always sorts.
    fn add_last(&mut self, instance: Instance) {
        self.load_requirements(&instance.program.clone());
        self.last.push(instance);
        sort_by_layer(&mut self.last, |i| i.program.layer);
    }

    /// Part of `CutscenePlayer::Load` (0x007E2117 to 0x007E214E) and the cut player's teardown: the byte put in the area's
    /// list's switch.
    pub fn set_area_enabled(&mut self, enabled: bool) {
        self.area_enabled = enabled;
    }

    /// The area's list's switch now.
    pub fn area_enabled(&self) -> bool {
        self.area_enabled
    }

    /// The area's list made anew (LoadFile 0x004582B0, ApplyAreaDataGrade 0x0067AFD0): the file's order, sorted once; the
    /// row's values over da_hsvmatrix's; then, once made current, its floats eased from the old list's (0x0067E392).
    /// LoadFile switches each effect it loads on (`SetEnabled(true)`, 0x00458351 and 0x004583F6) before adding it. A new
    /// effect starts off (the constructor 0x00461400 clears +4, and the file's builder ends each effect with
    /// `SetEnabled(false)`, 0x00469D20), so that is a rising edge: `effect_time` starts at 0, and `UpdateDependencies(1)`
    /// switches its requirements back on where they were off.
    ///
    /// Left: the file's own reading, which is DAOLib's layout reader's and gives this one list. That is the size and
    /// `GFF ` `V4.0` checks (0x004582D3 to 0x004582F5), the list field without a list (0x00458394), and the root's single
    /// effect, field 0xBCF (0x00458325), which the exe takes instead of the list 0xBD2 and adds with the sort
    /// (0x0045835D): the reader reads only 0xBD2, so a file holding 0xBCF needs it to hand that effect over as the one
    /// element, which sorted once ends the same.
    fn set_area(&mut self, effects: &[FrameEffect], grade: Option<&AreaGrade>) {
        let mut area = Vec::with_capacity(effects.len());
        for effect in effects {
            if let Some(program) = self.program(&effect.name) {
                self.load_requirements(&program.clone());
                let mut instance = Instance::new(program, Owner::Game);
                for (name, value) in &effect.parameters {
                    instance.set_from_layout(name, *value);
                }
                area.push(instance);
            }
        }
        sort_by_layer(&mut area, |i| i.program.layer);
        let old = std::mem::replace(&mut self.area, area);
        for at in 0..self.area.len() {
            self.update_dependencies((List::Area, at), UPDATE_ENABLE);
        }
        self.apply_grade(grade);
        blend_values_from(&mut self.area, &old, AREA_BLEND_SECONDS);
    }

    /// The area's row of areadata.gda over its list's da_hsvmatrix, where it has one (0x0067AFD0): an area's list without
    /// one has no matrix and no curve drawn.
    fn apply_grade(&mut self, grade: Option<&AreaGrade>) {
        let Some(grade) = grade else { return };
        if let Some(matrix) = self.area.iter_mut().find(|i| i.program.id == "da_hsvmatrix") {
            matrix.set_value("Brightness", grade.brightness);
            matrix.set_value("Contrast", grade.contrast);
            matrix.set_value("Hue", grade.hue);
            matrix.set_value("Saturation", grade.saturation);
        }
    }

    /// The frame effects' switch (0x00C1E8B5), as the options last gave it.
    pub fn frame_effects_enabled(&self) -> bool {
        self.on
    }

    /// The frame effects' detail level (0x00BF22C8), which an effect's `minlod` is held against.
    pub fn detail(&self) -> i32 {
        self.detail
    }

    /// The frame effects' part of `CClientOptions::ApplyChangedOptions` (0x005E1370). A changed
    /// `VideoOptions.EnableFrameBufferEffects` (0x005E1A10, `JZ` over the store when unchanged) has its byte (the client
    /// option at +0x4C0, 0x005E1A1E) stored as the switch (0x005E1A23). Then a changed `VideoOptions.GraphicsDetailLevel`
    /// (0x005E1B65, `JZ` over the call when unchanged) goes through `SetGraphicsDetailLevel` (0x005E1B77), which stores the
    /// level (0x00458ED3, 0x00BF22C8). Nothing else writes either, so each holds the option last applied, and the option
    /// differing from it is the option changed. True where either was stored.
    pub fn apply_changed_options(&mut self, options: &crate::ui::options::Options) -> bool {
        let on = options.number("VideoOptions.EnableFrameBufferEffects") != 0.0;
        let detail = crate::render::shadow::detail_of(options);
        if on == self.on && detail == self.detail {
            return false;
        }
        self.on = on;
        self.detail = detail;
        true
    }

    /// The frame effects' switch is SSFBEffectsEnabled::IsEnabled's byte (0x0046F670, 0x00C1E8B5).
    fn runs(on: bool, detail: i32, instance: &Instance) -> bool {
        (on || instance.program.available) && instance.enabled && instance.program.min_lod <= detail
    }

    fn list(&self, list: List) -> &Vec<Instance> {
        match list {
            List::First => &self.first,
            List::Area => &self.area,
            List::Last => &self.last,
        }
    }

    fn instance(&self, (list, at): Slot) -> &Instance {
        &self.list(list)[at]
    }

    fn instance_mut(&mut self, (list, at): Slot) -> &mut Instance {
        match list {
            List::First => &mut self.first[at],
            List::Area => &mut self.area[at],
            List::Last => &mut self.last[at],
        }
    }

    /// The effects `at` requires: each its program's `requires` names, the one in the first list, where `load_requirements`
    /// put it (the manager 0x00C1EAB0, 0x004574DF). This is the exe's requirements vector (+0x74); the graph is these names
    /// and the lists, not a second copy of it.
    fn requirements(&self, at: Slot) -> Vec<Slot> {
        self.instance(at)
            .program
            .requires
            .iter()
            .filter_map(|name| {
                let found = self.first.iter().position(|i| i.program.id.eq_ignore_ascii_case(name));
                found.map(|k| (List::First, k))
            })
            .collect()
    }

    /// Whether an effect other than `except` that requires `required` is enabled, over the first, area and last lists: the scan
    /// of the dependents vector (+0x64) that skips `this` (0x0045FB87) and ORs the enabled bytes (+4), stopping at the first
    /// enabled (0x0045FB91). The dependents are the instances whose program requires it, so `DetachFromRequirements`
    /// 0x0045F680 (flag 4, which removes an effect from each requirement's dependents when it is destroyed) is the effect's
    /// removal from its list.
    fn dependents_enabled(&self, required: &str, except: Slot) -> bool {
        [List::First, List::Area, List::Last].into_iter().any(|list| {
            self.list(list).iter().enumerate().any(|(k, i)| {
                (list, k) != except && i.enabled && i.program.requires.iter().any(|n| n.eq_ignore_ascii_case(required))
            })
        })
    }

    /// `FrameBufferEffect::SetEnabled` 0x0045FA10: the byte stored; nothing more if it did not change. On a rising edge the Start
    /// event (slot 4 with 0, Run 0x004600B0, whose BroadcastEvent puts `effect_time` to 0 where the effect runs) then
    /// `UpdateDependencies(1)` (0x0045FA50). On a falling edge the Stop event (slot 4 with 1, 0x0045FA2E) then
    /// `UpdateDependencies(2)` (0x0045FA34). Run tests the byte first (0x004600B3), already cleared for the Stop event, so
    /// that event does nothing to port.
    fn set_enabled(&mut self, at: Slot, enabled: bool) {
        let (on, detail) = (self.on, self.detail);
        let was = std::mem::replace(&mut self.instance_mut(at).enabled, enabled);
        if enabled == was {
            return;
        }
        if enabled {
            let instance = self.instance_mut(at);
            if Self::runs(on, detail, instance) {
                instance.time = 0.0;
            }
            self.update_dependencies(at, UPDATE_ENABLE);
        } else {
            self.update_dependencies(at, UPDATE_RELEASE);
        }
    }

    /// `UpdateDependencies` 0x0045F870: bit 1, then bit 2, each its own call (bit 4 is `dependents_enabled`'s note).
    fn update_dependencies(&mut self, at: Slot, flags: u8) {
        if flags & UPDATE_ENABLE != 0 {
            self.enable_dependencies(at);
        }
        if flags & UPDATE_RELEASE != 0 {
            self.release_requirements(at);
        }
    }

    /// `EnableDependencies` 0x0045F310: each requirement not enabled (0x0045F355) is given `SetEnabled(true)` and
    /// `UpdateDependencies(1)`, which recurses; nothing is switched off.
    fn enable_dependencies(&mut self, at: Slot) {
        for required in self.requirements(at) {
            if !self.instance(required).enabled {
                self.set_enabled(required, true);
                self.update_dependencies(required, UPDATE_ENABLE);
            }
        }
    }

    /// `ReleaseRequirements` 0x0045FAE0: each requirement no other dependent has enabled (0x0045FB97) is given
    /// `SetEnabled(false)` and `UpdateDependencies(2)`.
    fn release_requirements(&mut self, at: Slot) {
        for required in self.requirements(at) {
            let id = self.instance(required).program.id.clone();
            if !self.dependents_enabled(&id, at) {
                self.set_enabled(required, false);
                self.update_dependencies(required, UPDATE_RELEASE);
            }
        }
    }

    /// The area's own list is what the script commands name effects in (`Framebuffer.cpp` asks the object in 0x00C1E8B0, which
    /// an area made current sets to `area+0x5F4`; DAOLib dev/FRAME_EFFECTS.md): `FrameBufferEffects::Find` 0x00456CA0 takes the first
    /// whose name equals the given one without regard to case.
    fn find_area(&mut self, effect: &str) -> Option<&mut Instance> {
        self.area.iter_mut().find(|i| i.program.id.eq_ignore_ascii_case(effect))
    }

    /// `find_area`'s place.
    fn area_slot(&self, effect: &str) -> Option<Slot> {
        let at = self
            .area
            .iter()
            .position(|i| i.program.id.eq_ignore_ascii_case(effect))?;
        Some((List::Area, at))
    }

    /// `FB_SetEffectResource`: the effect found, its resource by `FindResource`, and only a float
    /// (type 3) given the value, by `FBFloat32Resource::SetValue` 0x0045ED90: as given, no clamp, a ramp stopped.
    pub fn script_set_resource(&mut self, effect: &str, resource: &str, value: f32) {
        if let Some(instance) = self.find_area(effect)
            && instance.float_at(resource).is_some()
        {
            // The value is loaded (FLD at 0x00651960, whose operand is 0x00651962) and SetValue called (CALL 0x0045ED90 at
            // 0x0065196A) only for a resource found whose type is 3 (0x0065195A, 0x0065195E).
            instance.set_value(resource, value);
        }
    }

    /// `FB_SetEffectEnabled`: the effect found is given `FrameBufferEffect::SetEnabled` 0x0045FA10.
    pub fn script_set_enabled(&mut self, effect: &str, enabled: bool) {
        // An effect not found (Find returned 0, tested at 0x00651A45) is ignored.
        if let Some(at) = self.area_slot(effect) {
            self.set_enabled(at, enabled); // CALL 0x0045FA10 at 0x00651A52
        }
    }

    fn book(&mut self) -> Option<&mut Instance> {
        self.last.iter_mut().find(|i| i.owner == Owner::Book)
    }

    fn book_slot(&self) -> Option<Slot> {
        let at = self.last.iter().position(|i| i.owner == Owner::Book)?;
        Some((List::Last, at))
    }

    /// ScreenFade::SetBlurState 0x0064C420, on the blur behind a full-screen screen: 0 fade in, unless already (enabled
    /// through SetEnabled 0x0045FA10, its Run(0) putting `effect_time` to 0), 1 fade out from the time now, over 1 s
    /// (HSLMatrixFade), 2 off.
    pub fn set_blur_state(&mut self, mode: u8) {
        let state = self.book_state;
        if let Some(at) = self.book_slot() {
            match mode {
                0 => {
                    if state != 0 {
                        self.set_enabled(at, true);
                        self.instance_mut(at).set_value("FadeDirection", 0.0);
                    }
                }
                // Mode 1 again while it is the state does nothing but store it (0x0064C48E).
                1 if state != 1 => {
                    let book = self.instance_mut(at);
                    let now = book.time;
                    book.set_value("FadeOutStart", now);
                    book.set_value("FadeDirection", 1.0);
                }
                1 => {}
                // Mode 2: SetEnabled(false) when the state is not already 2 (`SetBlurState` 0x0064C420, the `mode == 2` test).
                _ => {
                    if state != BLUR_OFF {
                        self.set_enabled(at, false);
                    }
                }
            }
        }
        self.book_state = mode;
    }

    /// The conversation's own da_dof (GameModeDialog's instance): in the last list on a line with no cut (0x0068E6EB), out
    /// otherwise (0x0068E2A5); its values set once, with SetValue, so unclamped.
    pub fn set_dialogue(&mut self, parameters: Option<&[(String, f32)]>) {
        let at = self.last.iter().position(|i| i.owner == Owner::Dialogue);
        match (parameters, at) {
            (None, Some(at)) => {
                self.last.remove(at);
            }
            (Some(parameters), None) => {
                if let Some(program) = self.program("da_dof") {
                    let mut instance = Instance::new(program, Owner::Dialogue);
                    for (name, value) in parameters {
                        instance.set_value(name, *value);
                    }
                    self.add_last(instance);
                }
            }
            _ => {}
        }
    }

    /// A cut's live AFBE actions (0x007D4500): each its own instance in the last list, added on its first live frame, every
    /// parameter set each frame, enabled by its actor, removed once no longer live (0x007D47DB).
    pub fn set_cut_effects(&mut self, effects: &[CutEffect]) {
        self.last
            .retain(|i| !matches!(i.owner, Owner::Cut(a, x) if !effects.iter().any(|e| e.actor == a && e.action == x)));
        for effect in effects {
            let owner = Owner::Cut(effect.actor, effect.action);
            if !self.last.iter().any(|i| i.owner == owner)
                && let Some(program) = self.program(&effect.effect)
            {
                self.add_last(Instance::new(program, owner));
            }
            if let Some(at) = self.last.iter().position(|i| i.owner == owner) {
                self.set_enabled((List::Last, at), effect.enabled);
                let instance = &mut self.last[at];
                for (name, value) in &effect.floats {
                    instance.set_value(name, *value);
                }
                for (name, element, value) in &effect.vectors {
                    if let Some(at) = instance.program.vectors.iter().position(|(n, _)| n == name)
                        && *element < 4
                    {
                        instance.vectors[at][*element] = *value;
                    }
                }
            }
        }
    }

    /// The frame's start for every effect that runs (Run 0x004600B0's BroadcastEvent): `effect_time` adds the frame's real
    /// seconds (0x0045EEE0), a ramp its own (0x0045F4B0). ApplicationTime adds them too, held while the game is paused
    /// (0x0052AE80, 0x005D55E3); a cutscene doesn't hold it (0x00692B5B), and Paragon's doesn't pause Time<Virtual>.
    fn begin_frame(&mut self, real: f32, paused: bool) {
        self.frame_time = real;
        if !paused {
            self.application_time += f64::from(real);
        }
        let (on, detail) = (self.on, self.detail);
        let area_enabled = self.area_enabled;
        for (at, list) in [&mut self.first, &mut self.area, &mut self.last]
            .into_iter()
            .enumerate()
        {
            // `Draw` (0x00456C14) passes no event to a list whose switch is off, the frame's start included.
            if at == AREA_LIST && !area_enabled {
                continue;
            }
            for instance in list.iter_mut().filter(|i| Self::runs(on, detail, i)) {
                instance.time += real;
                for float in &mut instance.floats {
                    if let Some(ramp) = float.ramp.as_mut()
                        && !ramp.advance(real)
                    {
                        float.ramp = None;
                    }
                }
            }
        }
        // INFERRED: mode 2 (GUIBookback::Close, its movie's outro over): once the fade-out has drawn itself away.
        if self.book_state == 1
            && let Some(book) = self.book()
            && book.time - book.get("FadeOutStart") >= 1.0
        {
            self.set_blur_state(2);
        }
    }

    /// The source's value in an instance, now.
    fn value_of(&self, instance: &Instance, source: &Source, out: &mut Vec<PlannedValue>) {
        let literal = match source {
            Source::Literal(v) => *v,
            Source::Float(at) => instance.floats[*at].get_value(),
            Source::Vector(at) => {
                out.extend(instance.vectors[*at].to_array().map(PlannedValue::Literal));
                return;
            }
            Source::TargetSize(name, height) => {
                out.push(if *height {
                    PlannedValue::TargetHeight(name.clone())
                } else {
                    PlannedValue::TargetWidth(name.clone())
                });
                return;
            }
            Source::Runtime(Runtime::BackBufferWidth) => {
                out.push(PlannedValue::Width);
                return;
            }
            Source::Runtime(Runtime::BackBufferHeight) => {
                out.push(PlannedValue::Height);
                return;
            }
            Source::Runtime(Runtime::EffectTime) => instance.time,
            Source::Runtime(Runtime::FocalPlane) => self.focal_plane,
            Source::Runtime(Runtime::ApplicationTime) => self.application_time as f32,
            Source::Runtime(Runtime::FrameTime) => self.frame_time,
            Source::Runtime(Runtime::CameraNear) => self.near,
        };
        out.push(PlannedValue::Literal(literal));
    }

    /// The frame's steps: the three lists in order (0x00456E70), what runs of each, in its order.
    pub(crate) fn plan(&self) -> FramePlan {
        let mut plan = FramePlan {
            curve: self.curve.clone(),
            ..default()
        };
        // The area's list is drawn only with its own switch on (`Draw` 0x00456C14).
        let area: &[Instance] = if self.area_enabled { &self.area } else { &[] };
        for instance in self
            .first
            .iter()
            .chain(area)
            .chain(&self.last)
            .filter(|i| Self::runs(self.on, self.detail, i))
        {
            // An effect with no EndFrame steps (da_distortion here) makes no target of this plan.
            for target in instance
                .program
                .targets
                .iter()
                .filter(|_| !instance.program.steps.is_empty())
            {
                if !plan.targets.iter().any(|t| t.name == target.name) {
                    plan.targets.push(target.clone());
                }
            }
            for step in &instance.program.steps {
                plan.steps.push(match step {
                    Step::Copy { source, destination } => PlannedStep::Copy {
                        source: source.clone(),
                        destination: destination.clone(),
                    },
                    Step::Draw(draw) => {
                        let mut values = Vec::with_capacity(draw.values.len());
                        for source in &draw.values {
                            self.value_of(instance, source, &mut values);
                        }
                        PlannedStep::Draw(PlannedDraw {
                            semantic: draw.semantic,
                            into: draw.into.clone(),
                            inputs: draw.inputs.clone(),
                            values,
                        })
                    }
                });
            }
        }
        // An unshared target is its instance's own texture, made at its load (Create 0x00461C00 at 0x00461D03) and kept
        // as long as the instance is, running or not; the render world lets go of one no plan names.
        for target in self
            .first
            .iter()
            .chain(&self.area)
            .chain(&self.last)
            .flat_map(|i| &i.program.targets)
            .filter(|t| !t.shared)
        {
            if !plan.targets.iter().any(|t| t.name == target.name) {
                plan.targets.push(target.clone());
            }
        }
        plan
    }
}

/// A colour curve out of the install (`cc_<area>.dds`, `da_defaultcc.dds`; 256 by 1 in the game's files), as stored and
/// whatever its size, under the name `texture_load_name` gives: TextureManager::Load 0x00845D80 takes the texture as it is.
fn load_curve(install: &Index, images: &mut Assets<Image>, name: &str) -> Option<Handle<Image>> {
    let name = texture_load_name(|f| install.has(f), name);
    let read = install
        .read_shipped(&format!("{name}.dds"))
        .and_then(|bytes| daolib_sys::Picture::decode(&bytes, false));
    match read {
        Ok(picture) => Some(images.add(curve_image(&picture))),
        Err(e) => {
            warn!("{name}.dds: {e}");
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

/// The name TextureManager::Load 0x00845D80 loads a texture under: its own, or, where the install has no such texture,
/// `default_missing` (Load loads again under the global 0x00C39DA0 at 0x008461CA). So an area naming a curve the game
/// lacks draws through default_missing, not the default curve (GetColorCurveTextureRef 0x004560D0 takes the default only
/// for no area curve), and so does the start-up's default curve where da_defaultcc is missing.
fn texture_load_name<'a>(has: impl Fn(&str) -> bool, name: &'a str) -> &'a str {
    if has(&format!("{name}.dds")) {
        name
    } else {
        crate::world::level::MISSING_TEXTURE.trim_end_matches(".dds")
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
    let mut effects = FrameEffects {
        install: Some(install.0.clone()),
        detail: (options.number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, 3),
        on: options.number("VideoOptions.EnableFrameBufferEffects") != 0.0,
        ..default()
    };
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

/// The level's list and the area's row as they change (0x0067B1B0 making an area current): the curve the area's, else the
/// default (0x004560D0); the row's values on what it holds.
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
        effects.curve = grade
            .0
            .as_ref()
            .filter(|g| !g.curve.is_empty())
            .and_then(|g| set_area_color_curve(&install.0, &mut images, &g.curve))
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

    /// SetEnabled 0x0045FA10: the Start event (effect_time to 0) on a rising edge only, and only where the effect runs.
    #[test]
    fn enabling_restarts_the_time_on_the_edge() {
        let mut effects = FrameEffects::default();
        let mut i = Instance::new(named("da_fade", 10, 0, false), Owner::Cut(0, 0));
        i.time = FIXTURE_TIME;
        effects.last.push(i);
        let at = (List::Last, 0);
        effects.set_enabled(at, true);
        assert_eq!(effects.last[0].time, FIXTURE_TIME, "already enabled: no edge");
        effects.set_enabled(at, false);
        assert_eq!(effects.last[0].time, FIXTURE_TIME);
        effects.set_enabled(at, true);
        assert_eq!(effects.last[0].time, 0.0);
    }

    /// Fixture: an `effect_time` the edge test expects kept or reset.
    const FIXTURE_TIME: f32 = 3.0;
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

    fn frame_buffer_effects_option(value: &str) -> crate::ui::options::Options {
        crate::ui::options::Options::from_texts(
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
            crate::ui::options::Options::from_texts(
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

    /// `minlod` above the detail is skipped (0x004600B9), and with the frame effects off only an available effect runs
    /// (0x00456C70): da_colorfade alone in the game's files.
    #[test]
    fn what_runs() {
        let run = |p: Arc<Program>, on, detail, enabled| {
            let mut i = Instance::new(p, Owner::Game);
            i.enabled = enabled;
            FrameEffects::runs(on, detail, &i)
        };
        assert!(run(named("da_fade", 10, 1, false), true, 1, true));
        assert!(!run(named("da_fade", 10, 1, false), true, 0, true));
        assert!(!run(named("da_bloom", 10, 0, false), false, 2, true));
        assert!(run(named("da_colorfade", 40, 0, true), false, 2, true));
        assert!(!run(named("da_bloom", 10, 0, false), true, 2, false));
    }

    /// An `.arl`'s value and the engine's are both set as given (SetValue 0x0045ED90 through LoadFBEffectFromGFF
    /// 0x00457DF0); only a file's own default is clamped, and only by a range written before it (SetAttribute 0x0045DDE0).
    #[test]
    fn who_clamps() {
        let mut i = Instance::new(named("x", 0, 0, false), Owner::Game);
        i.set_from_layout("value", 20.0);
        assert_eq!(i.get("Value"), 20.0);
        i.set_value("Value", -3.0);
        assert_eq!(i.get("Value"), -3.0);
        let attrs = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect::<Vec<_>>()
        };
        assert_eq!(float_default(&attrs(&[("value", "9"), ("range", "0 2")])), 9.0);
        assert_eq!(float_default(&attrs(&[("range", "0 2"), ("value", "9")])), 2.0);
        assert_eq!(float_default(&attrs(&[("range", "0 2"), ("value", "-9")])), 0.0);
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

    /// An area's floats ease over 2 s from the old list's (0x0067E392), moving only while the effect runs.
    #[test]
    fn an_area_eases_from_the_last() {
        let mut effects = FrameEffects::default();
        let p = named("da_bloom", 10, 0, false);
        effects.area = vec![Instance::new(p.clone(), Owner::Game)];
        let mut new = vec![Instance::new(p, Owner::Game)];
        new[0].set_value("Value", 2.0);
        blend_values_from(&mut new, &effects.area, AREA_BLEND_SECONDS);
        effects.area = new;
        assert_eq!(effects.area[0].get("Value"), 1.0);
        effects.begin_frame(1.0, false);
        assert!((effects.area[0].get("Value") - 1.5).abs() < 1e-6);
        effects.area[0].enabled = false;
        effects.begin_frame(0.5, false);
        assert!((effects.area[0].get("Value") - 1.5).abs() < 1e-6);
        effects.area[0].enabled = true;
        effects.begin_frame(1.0, false);
        assert_eq!(effects.area[0].get("Value"), 2.0);
        assert!(effects.area[0].floats[0].ramp.is_none());
    }

    /// An instance of an effect named "x" with one float, `Value`, set to `value`.
    fn holding(value: f32) -> Instance {
        let mut i = Instance::new(named("x", 0, 0, false), Owner::Game);
        i.set_value("Value", value);
        i
    }

    /// BlendFrom 0x0045EDC0: values apart by more than 1e-6 (0x00AE7714) start a ramp from the other's value to this one's
    /// over the duration (FloatRamp::Begin 0x0045E0C0).
    #[test]
    fn a_blend_ramps_from_the_others_value_to_this_ones() {
        let mut effects = FrameEffects::default();
        let mut this = holding(3.0);
        this.blend_from(&holding(1.0), 2.0);
        assert_eq!(this.get("Value"), 1.0);
        effects.area = vec![this];
        effects.begin_frame(1.0, false);
        assert!((effects.area[0].get("Value") - 2.0).abs() < 1e-6);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.area[0].get("Value"), 3.0);
    }

    /// Values within 1e-6 start nothing (0x0045EDFD), and a ramp already running keeps on.
    #[test]
    fn a_blend_within_the_least_changes_nothing() {
        let mut this = holding(2.0);
        this.blend_from(&holding(2.0 + RAMP_LEAST / 2.0), 2.0);
        assert!(this.floats[0].ramp.is_none());
        assert_eq!(this.get("Value"), 2.0);
        this.blend_from(&holding(0.0), 2.0);
        this.floats[0].ramp.as_mut().expect("ramp").elapsed = 1.0;
        this.blend_from(&holding(2.0), 2.0);
        let ramp = this.floats[0].ramp.expect("still running");
        assert_eq!((ramp.from, ramp.elapsed), (0.0, 1.0));
        assert_eq!(this.get("Value"), 1.0);
    }

    /// The other's value is its current one (GetValue 0x0045EDB0): partway along its ramp, not the ramp's end.
    #[test]
    fn a_blend_starts_from_the_others_current_value() {
        let mut other = holding(3.0);
        other.floats[0].ramp = Some(Ramp {
            from: 1.0,
            duration: 2.0,
            elapsed: 1.0,
        });
        let mut this = holding(5.0);
        this.blend_from(&other, 2.0);
        assert_eq!(this.get("Value"), 2.0);
        assert_eq!(this.floats[0].ramp.expect("ramp").from, 2.0);
    }

    /// This float's own value (+0x2C) is compared, not its current one: an other equal to its end starts nothing while
    /// it ramps.
    #[test]
    fn a_blend_compares_this_ones_own_value() {
        let mut this = holding(4.0);
        this.floats[0].ramp = Some(Ramp {
            from: 0.0,
            duration: 2.0,
            elapsed: 1.0,
        });
        assert_eq!(this.get("Value"), 2.0);
        this.blend_from(&holding(4.0), 2.0);
        assert_eq!(this.floats[0].ramp.expect("ramp").from, 0.0);
        assert_eq!(this.get("Value"), 2.0);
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
                vectors: vec![("Value".to_owned(), Vec4::splat(9.0))],
                ..(*named("x", 0, 0, false)).clone()
            }),
            Owner::Game,
        );
        let mut this = holding(3.0);
        this.blend_from(&other, 2.0);
        assert!(this.floats[0].ramp.is_none());
        assert_eq!(this.get("Value"), 3.0);
    }

    /// FloatRamp::Begin 0x0045E0C0 runs a ramp only for a duration above 0 (0x0045E0E5): else the value is this one's at
    /// once and a running ramp stops.
    #[test]
    fn a_blend_of_no_duration_sets_the_value_at_once() {
        for duration in [0.0, -1.0] {
            let mut this = holding(3.0);
            this.blend_from(&holding(1.0), duration);
            assert!(this.floats[0].ramp.is_none());
            assert_eq!(this.get("Value"), 3.0);
            this.blend_from(&holding(1.0), 2.0);
            assert_eq!(this.get("Value"), 1.0);
            this.blend_from(&holding(1.0), duration);
            assert!(this.floats[0].ramp.is_none());
            assert_eq!(this.get("Value"), 3.0);
        }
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
            vectors: vec![("Tint".to_owned(), Vec4::splat(1.0))],
            ..(*named("x", 0, 0, false)).clone()
        });
        let mut this = Instance::new(program.clone(), Owner::Game);
        let mut other = Instance::new(program, Owner::Game);
        this.vectors[0] = Vec4::new(1.0, 2.0, 3.0, 4.0);
        other.vectors[0] = Vec4::new(5.0, 6.0, 7.0, 8.0);
        this.set_value("Value", 3.0);
        other.set_value("Value", 1.0);
        let mut list = vec![this];
        let other = [other];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(list[0].vectors[0], Vec4::new(1.0, 2.0, 3.0, 4.0));
        assert_eq!(other[0].vectors[0], Vec4::new(5.0, 6.0, 7.0, 8.0));
        assert_eq!(list[0].floats[0].ramp.map(|r| (r.from, r.duration)), Some((1.0, 2.0)));
    }

    /// A blend leaves this float's own value (+0x2C): the ramp ends at it.
    #[test]
    fn a_blend_keeps_this_ones_own_value() {
        let mut this = holding(3.0);
        this.blend_from(&holding(-4.0), 2.0);
        assert_eq!(this.floats[0].value, 3.0);
        assert_eq!(this.get("Value"), -4.0);
        this.floats[0].ramp.as_mut().expect("ramp").elapsed = 2.0;
        assert_eq!(this.get("Value"), 3.0);
    }

    fn ramp(from: f32, duration: f32, elapsed: f32) -> Ramp {
        Ramp {
            from,
            duration,
            elapsed,
        }
    }

    /// FloatRamp::Advance 0x0045F080: dt is added to the time, and the value is from + (to - from) * time / duration.
    #[test]
    fn a_ramp_advances_linearly() {
        let mut float = Float {
            value: 10.0,
            ramp: Some(ramp(2.0, 4.0, 0.0)),
        };
        assert!(float.ramp.as_mut().expect("ramp").advance(1.0));
        assert_eq!(float.ramp.expect("ramp").elapsed, 1.0);
        assert_eq!(float.get_value(), 4.0);
        assert!(float.ramp.as_mut().expect("ramp").advance(1.0));
        assert_eq!(float.get_value(), 6.0);
    }

    /// The time is held at the duration (0x0045F0B7): a dt past the end does not overshoot, and the ramp ends.
    #[test]
    fn a_ramp_holds_its_time_at_the_duration() {
        let mut r = ramp(0.0, 2.0, 1.5);
        assert!(!r.advance(5.0));
        assert_eq!(r.elapsed, 2.0);
        let float = Float {
            value: 8.0,
            ramp: Some(r),
        };
        assert_eq!(float.get_value(), 8.0);
    }

    /// The ramp ends once time / duration is 1 or more (0x0045F0DB); the float then reads its own value (GetValue
    /// 0x0045EDB0), through begin_frame.
    #[test]
    fn a_ramp_ends_at_a_ratio_of_one() {
        let mut r = ramp(0.0, 2.0, 1.0);
        assert!(!r.advance(1.0));
        let mut r = ramp(0.0, 2.0, 1.0);
        assert!(r.advance(0.5));
        let mut effects = FrameEffects::default();
        let mut i = holding(5.0);
        i.floats[0].ramp = Some(ramp(1.0, 2.0, 1.0));
        effects.first.push(i);
        effects.begin_frame(1.0, false);
        assert!(effects.first[0].floats[0].ramp.is_none());
        assert_eq!(effects.first[0].get("Value"), 5.0);
    }

    /// FBFloat32Resource::OnEvent 0x0045F4B0: the frame's start (event 2) moves a running ramp on by the frame's
    /// seconds (g_effectDeltaTime 0x00C1E8B8), its value along it.
    #[test]
    fn the_frames_start_advances_a_running_ramp_by_the_frames_seconds() {
        let mut effects = FrameEffects::default();
        let mut i = holding(6.0);
        i.floats[0].ramp = Some(ramp(2.0, 4.0, 0.0));
        effects.first.push(i);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.first[0].floats[0].ramp.expect("ramp").elapsed, 1.0);
        assert_eq!(effects.first[0].get("Value"), 3.0);
        effects.begin_frame(0.5, false);
        assert_eq!(effects.first[0].floats[0].ramp.expect("ramp").elapsed, 1.5);
        assert_eq!(effects.first[0].get("Value"), 3.5);
    }

    /// A ramp that has ended (its running byte at +0x54 clear, 0x0045F4B7) is not advanced: the value stays.
    #[test]
    fn the_frames_start_leaves_an_ended_ramp() {
        let mut effects = FrameEffects::default();
        effects.first.push(holding(6.0));
        effects.begin_frame(1.0, false);
        assert!(effects.first[0].floats[0].ramp.is_none());
        assert_eq!(effects.first[0].get("Value"), 6.0);
    }

    /// Only event 2 advances (0x0045F4B5): Start (event 0, from SetEnabled 0x0045FA10) leaves the ramp where it is.
    #[test]
    fn another_event_does_not_move_the_ramp() {
        let mut effects = FrameEffects::default();
        let mut i = holding(6.0);
        i.floats[0].ramp = Some(ramp(2.0, 4.0, 1.0));
        effects.first.push(i);
        effects.set_enabled((List::First, 0), false);
        effects.set_enabled((List::First, 0), true);
        assert_eq!(effects.first[0].floats[0].ramp.expect("ramp").elapsed, 1.0);
        assert_eq!(effects.first[0].get("Value"), 3.0);
    }

    /// A frame carrying the ramp to its duration or past stops it at the target (Advance clears the running byte at
    /// 0x0045F0E0), and later frames do not advance it (0x0045F4B7).
    #[test]
    fn a_ramp_carried_past_its_duration_stops_at_the_target() {
        let mut effects = FrameEffects::default();
        let mut i = holding(6.0);
        i.floats[0].ramp = Some(ramp(2.0, 4.0, 3.0));
        effects.first.push(i);
        effects.begin_frame(5.0, false);
        assert!(effects.first[0].floats[0].ramp.is_none());
        assert_eq!(effects.first[0].get("Value"), 6.0);
        effects.begin_frame(1.0, false);
        assert!(effects.first[0].floats[0].ramp.is_none());
        assert_eq!(effects.first[0].get("Value"), 6.0);
    }

    /// A ramp with no duration above 0, or a time not short of it, is left as it is (0x0045F08A, 0x0045F099).
    #[test]
    fn a_ramp_not_running_forward_does_not_move() {
        for (duration, elapsed) in [(0.0, 0.0), (-1.0, 0.0), (2.0, 2.0), (2.0, 3.0)] {
            let mut r = ramp(0.0, duration, elapsed);
            assert!(r.advance(1.0));
            assert_eq!(r.elapsed, elapsed);
        }
    }

    /// A ratio that is not a number does not end the ramp (0x0045F0DB's parity jump).
    #[test]
    fn an_unordered_ratio_keeps_the_ramp() {
        let mut r = ramp(0.0, 2.0, 0.0);
        assert!(r.advance(f32::NAN));
        assert!(r.elapsed.is_nan());
    }

    /// SetAreaColorCurve 0x00458990: a curve the install has is loaded under the area's own name (0x004589BB).
    #[test]
    fn set_area_color_curve_0x00458990_loads_the_areas_own_curve_where_the_install_has_it() {
        let has = |f: &str| f == "cc_lothering.dds";
        assert_eq!(texture_load_name(has, "cc_lothering"), "cc_lothering");
    }

    /// TextureManager::Load 0x00845D80 loads `default_missing` (0x00C39DA0, at 0x008461CA) for a name it does not find, and
    /// that, not the default curve, fills the area's slot (GetColorCurveTextureRef 0x004560D0 takes the default only empty).
    #[test]
    fn set_area_color_curve_0x00458990_takes_default_missing_for_a_curve_the_install_lacks() {
        let has = |f: &str| f == crate::world::level::MISSING_TEXTURE || f == "da_defaultcc.dds";
        let name = texture_load_name(has, "cc_lothering");
        assert_eq!(format!("{name}.dds"), crate::world::level::MISSING_TEXTURE);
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
        assert_eq!(texture_load_name(has, DEFAULT_COLOR_CURVE), "da_defaultcc");
    }

    /// Load 0x00845D80 answers a missing da_defaultcc with default_missing (0x00C39DA0, at 0x008461CA): the default slot
    /// 0x00C1EB20 is never left empty.
    #[test]
    fn startup_0x00458b10_takes_default_missing_for_a_missing_default_curve() {
        let has = |f: &str| f == crate::world::level::MISSING_TEXTURE;
        let name = texture_load_name(has, DEFAULT_COLOR_CURVE);
        assert_eq!(format!("{name}.dds"), crate::world::level::MISSING_TEXTURE);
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

    /// BlendValuesFrom 0x00456EE0: each effect of the list blends from the other list's effect of its name (Find at
    /// 0x00456F39), over the time given (0x00456F42, BlendFrom 0x00456F4E), whatever the other list's order.
    #[test]
    fn blend_values_from_0x00456ee0_blends_each_effect_from_the_other_lists_of_its_name_over_t() {
        let mut list = vec![valued("da_bloom", 2.0), valued("da_fade", 3.0)];
        let other = vec![valued("da_fade", 5.0), valued("da_bloom", 1.0)];
        blend_values_from(&mut list, &other, 0.75);
        assert_eq!(ramp_of(&list[0]), Some((1.0, 0.75)));
        assert_eq!(ramp_of(&list[1]), Some((5.0, 0.75)));
        assert_eq!(list[0].get("Value"), 1.0, "a ramp starts at the other's value");
        assert_eq!(list[1].get("Value"), 5.0);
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

    /// Find finding nothing skips BlendFrom (JZ 0x00456F40): the effect keeps its value, with no ramp.
    #[test]
    fn blend_values_from_0x00456ee0_leaves_an_effect_the_other_list_lacks() {
        let mut list = vec![valued("da_bloom", 2.0), valued("da_fade", 3.0)];
        let other = vec![valued("da_fade", 5.0)];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(ramp_of(&list[0]), None);
        assert_eq!(list[0].get("Value"), 2.0);
        assert_eq!(
            ramp_of(&list[1]),
            Some((5.0, 2.0)),
            "the effect after it is still visited"
        );
    }

    /// BlendFrom is called on this list's effect (ECX at 0x00456F47) with the other's as its argument: the other list is
    /// only read.
    #[test]
    fn blend_values_from_0x00456ee0_leaves_the_other_list_as_it_was() {
        let mut list = vec![valued("da_bloom", 2.0)];
        let other = vec![valued("da_bloom", 1.0)];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(ramp_of(&other[0]), None);
        assert_eq!(other[0].get("Value"), 1.0);
    }

    /// An empty list walks nothing (0x00456F2E), and an empty other list finds nothing (0x00456D0A).
    #[test]
    fn blend_values_from_0x00456ee0_blends_nothing_with_an_empty_list() {
        let mut list = vec![valued("da_bloom", 2.0)];
        blend_values_from(&mut list, &[], 2.0);
        assert_eq!(ramp_of(&list[0]), None);
        assert_eq!(list[0].get("Value"), 2.0);
        let mut empty: Vec<Instance> = Vec::new();
        blend_values_from(&mut empty, &[valued("da_bloom", 1.0)], 2.0);
        assert!(empty.is_empty());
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
        effects.begin_frame(0.5, false);
        assert!(effects.last[0].enabled);
        effects.begin_frame(0.5, false);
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

    /// An effect copying into a target `name` sized `width` by `height`.
    fn copying_into(id: &str, name: &str, width: &str, height: &str) -> Arc<Program> {
        Arc::new(Program {
            steps: vec![Step::Copy {
                source: Surface::BackBuffer,
                destination: Surface::Target(name.into()),
            }],
            targets: vec![TargetSize {
                name: name.into(),
                width: width.to_owned(),
                height: height.to_owned(),
                shared: true,
                own_texture: true,
            }],
            ..Arc::into_inner(named(id, 0, 0, false)).expect("one holder")
        })
    }

    /// RegisterSharedTarget 0x00458E50 stores a target under its name (0x00458E5A-0x00458E6C), and an effect naming it
    /// finds that one: two effects naming one target make one target of the frame, which both copy into.
    #[test]
    fn effects_naming_one_target_share_it() {
        let mut effects = FrameEffects::default();
        effects
            .first
            .push(Instance::new(copying_into("a", "Shared", "4", "4"), Owner::Game));
        effects
            .first
            .push(Instance::new(copying_into("b", "Shared", "4", "4"), Owner::Game));
        let plan = effects.plan();
        assert_eq!(plan.targets.len(), 1);
        assert_eq!(plan.targets[0].name.as_ref(), "Shared");
        let into: Vec<&Surface> = plan
            .steps
            .iter()
            .map(|s| match s {
                PlannedStep::Copy { destination, .. } => destination,
                PlannedStep::Draw(_) => panic!("a copy was planned"),
            })
            .collect();
        assert_eq!(
            into,
            [&Surface::Target("Shared".into()), &Surface::Target("Shared".into())]
        );
    }

    /// One entry a name (0x00458E64, the map's operator[]): targets of different names are each their own.
    #[test]
    fn targets_of_different_names_are_each_their_own() {
        let mut effects = FrameEffects::default();
        effects
            .first
            .push(Instance::new(copying_into("a", "One", "4", "4"), Owner::Game));
        effects
            .first
            .push(Instance::new(copying_into("b", "Two", "4", "4"), Owner::Game));
        let plan = effects.plan();
        let names: Vec<&str> = plan.targets.iter().map(|t| t.name.as_ref()).collect();
        assert_eq!(names, ["One", "Two"]);
    }

    /// Create 0x00461C00 registers a shared target only when its name is not yet registered (0x00461C3C-0x00461C54
    /// adopts the registered one instead): the first effect's target is the one the name keeps, its size with it.
    #[test]
    fn a_registered_name_keeps_its_first_target() {
        let mut effects = FrameEffects::default();
        effects
            .first
            .push(Instance::new(copying_into("a", "Shared", "4", "8"), Owner::Game));
        effects
            .first
            .push(Instance::new(copying_into("b", "Shared", "16", "32"), Owner::Game));
        let plan = effects.plan();
        assert_eq!(
            plan.targets,
            [TargetSize {
                name: "Shared".into(),
                width: "4".to_owned(),
                height: "8".to_owned(),
                shared: true,
                own_texture: true,
            }]
        );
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

    /// Create 0x00461C00: a load's unshared target is its own texture wherever the effect names it: as what a draw goes
    /// into, as a draw's texture and as a size read, and as a copy's source; a shared target beside it keeps its name.
    #[test]
    fn create_0x00461c00_names_a_loads_own_texture_wherever_the_target_is_named() {
        let target = |name: &str, shared: bool| TargetSize {
            name: name.into(),
            width: "4".to_owned(),
            height: "4".to_owned(),
            shared,
            own_texture: true,
        };
        let read = Program {
            targets: vec![target("Own", false), target("Common", true)],
            steps: vec![
                Step::Draw(Draw {
                    semantic: 0,
                    into: Surface::Target("Own".into()),
                    inputs: [Texture::Target("Own".into()), Texture::Target("Common".into())],
                    values: vec![
                        Source::TargetSize("Own".into(), false),
                        Source::TargetSize("Common".into(), true),
                    ],
                }),
                Step::Copy {
                    source: Surface::Target("Own".into()),
                    destination: Surface::Target("Common".into()),
                },
            ],
            ..Arc::into_inner(named("x", 0, 0, false)).expect("one holder")
        };
        let mut shared = SharedTargets::default();
        let own = loaded(Arc::new(read), &mut shared);
        let texture = own.targets[0].name.clone();
        assert_ne!(texture.as_ref(), "Own");
        assert_eq!(own.targets[1].name.as_ref(), "Common");
        assert_eq!(
            own.steps,
            [
                Step::Draw(Draw {
                    semantic: 0,
                    into: Surface::Target(texture.clone()),
                    inputs: [Texture::Target(texture.clone()), Texture::Target("Common".into())],
                    values: vec![
                        Source::TargetSize(texture.clone(), false),
                        Source::TargetSize("Common".into(), true),
                    ],
                }),
                Step::Copy {
                    source: Surface::Target(texture),
                    destination: Surface::Target("Common".into()),
                },
            ]
        );
        // The unshared target registered nothing.
        assert!(!shared.is_registered("Own"));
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

    /// AdoptShared 0x00461B30: a target whose name is registered takes the registered texture (ResourceHandle::operator=
    /// at 0x00461B92, from Create 0x00461C00 at 0x00461C54), so every later effect naming it, whatever size it gives,
    /// copies into the one target of the frame.
    #[test]
    fn adopt_shared_0x00461b30_makes_every_effect_naming_a_target_use_one() {
        let mut effects = FrameEffects::default();
        for (id, width, height) in [("a", "4", "8"), ("b", "16", "32"), ("c", "4", "8")] {
            effects
                .first
                .push(Instance::new(copying_into(id, "Shared", width, height), Owner::Game));
        }
        let plan = effects.plan();
        assert_eq!(plan.targets.len(), 1);
        assert_eq!(copied_into(&plan), [&Surface::Target("Shared".into()); 3]);
    }

    /// AdoptShared 0x00461B30: the adopting target's width and height are the registered texture's (0x00461BBD,
    /// 0x00461BC2), not its own attributes: whichever later effect names it, the first one's size stays.
    #[test]
    fn adopt_shared_0x00461b30_takes_the_registered_targets_size() {
        let mut effects = FrameEffects::default();
        for (id, width, height) in [
            ("a", "BACKBUFFER_WIDTH/2", "BACKBUFFER_HEIGHT/2"),
            ("b", "8", "8"),
            ("c", "2", "64"),
        ] {
            effects
                .first
                .push(Instance::new(copying_into(id, "Shared", width, height), Owner::Game));
        }
        assert_eq!(
            effects.plan().targets,
            [TargetSize {
                name: "Shared".into(),
                width: "BACKBUFFER_WIDTH/2".to_owned(),
                height: "BACKBUFFER_HEIGHT/2".to_owned(),
                shared: true,
                own_texture: true,
            }]
        );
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

    /// 0x0045D9F2-0x0045D9FA: the back buffer's width and height are what `backbuffer_width` and `backbuffer_height`
    /// resolve to in a size (ParseSize 0x0045DA20 matches them in any case).
    #[test]
    fn the_back_buffer_words_are_its_width_and_height() {
        assert_eq!(parse_size("backbuffer_width", 800, 600), 800);
        assert_eq!(parse_size("backbuffer_height", 800, 600), 600);
        assert_eq!(parse_size("BackBuffer_Height", 800, 600), 600);
    }

    /// AdvanceApplicationTime 0x0052AE80 stores the frame's seconds as the frame time before the pause test (FST at
    /// 0x0052AE8B): replaced each frame, paused or not.
    #[test]
    fn advance_application_time_0x0052ae80_the_frame_time_is_the_last_step() {
        let mut effects = FrameEffects::default();
        effects.begin_frame(1.0, false);
        effects.begin_frame(0.25, false);
        assert_eq!(effects.frame_time, 0.25);
        effects.begin_frame(0.5, true);
        assert_eq!(effects.frame_time, 0.5);
    }

    /// Not paused, the application time adds each frame's seconds (FADD at 0x0052AE90).
    #[test]
    fn advance_application_time_0x0052ae80_sums_unpaused_steps() {
        let mut effects = FrameEffects::default();
        for step in [1.0, 0.5, 0.25] {
            effects.begin_frame(step, false);
        }
        assert_eq!(effects.application_time, 1.75);
    }

    /// Paused, the step is dropped (FSTP ST0 at 0x0052AE99), and the sum resumes from the held value.
    #[test]
    fn advance_application_time_0x0052ae80_holds_while_paused_and_resumes() {
        let mut effects = FrameEffects::default();
        effects.begin_frame(1.0, false);
        effects.begin_frame(2.0, true);
        effects.begin_frame(3.0, true);
        assert_eq!(effects.application_time, 1.0);
        effects.begin_frame(0.5, false);
        assert_eq!(effects.application_time, 1.5);
    }

    /// The sum is a double (FSTP double at 0x0052AE93): a step a float sum would lose still counts.
    #[test]
    fn advance_application_time_0x0052ae80_sums_in_a_double() {
        let mut effects = FrameEffects::default();
        effects.application_time = 16_777_216.0;
        effects.begin_frame(1.0, false);
        assert_eq!(effects.application_time, 16_777_217.0);
    }

    /// ApplicationTime holds while paused, an effect's own time doesn't (0x0052AE80 against 0x0045EEE0).
    #[test]
    fn the_two_clocks() {
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        effects.begin_frame(1.0, false);
        effects.begin_frame(1.0, true);
        assert_eq!(effects.application_time, 1.0);
        assert_eq!(effects.first[0].time, 2.0);
    }

    /// FrameTime (usage 0x2B, 0x004F88ED) is `g_graphics+0x3C`, which AdvanceApplicationTime stores before its pause test
    /// (0x0052AE8B): the last frame's seconds, paused or not, while ApplicationTime holds.
    #[test]
    fn frame_time_is_the_last_frames_seconds_even_paused() {
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        effects.begin_frame(0.5, false);
        effects.begin_frame(0.25, true);
        let mut out = Vec::new();
        let i = &effects.first[0];
        effects.value_of(i, &Source::Runtime(Runtime::FrameTime), &mut out);
        effects.value_of(i, &Source::Runtime(Runtime::ApplicationTime), &mut out);
        assert_eq!(out, vec![PlannedValue::Literal(0.25), PlannedValue::Literal(0.5)]);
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

    /// Start (event 0, through Run 0x004600B0 from SetEnabled 0x0045FA10) puts `effect_time` to 0 (0x0045EFD2).
    #[test]
    fn start_puts_effect_time_to_zero() {
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        effects.begin_frame(3.0, false);
        effects.set_enabled((List::First, 0), false);
        assert_eq!(effects.first[0].time, 3.0);
        effects.set_enabled((List::First, 0), true);
        assert_eq!(effects.first[0].time, 0.0);
        effects.begin_frame(0.5, false);
        assert_eq!(effects.first[0].time, 0.5);
    }

    /// `effect_time` keeps adding, unclamped and unwrapped, until a Start.
    #[test]
    fn effect_time_counts_without_bound() {
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        for _ in 0..1000 {
            effects.begin_frame(10.0, false);
        }
        assert_eq!(effects.first[0].time, 10000.0);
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

    /// Only an effect that runs gets BeginFrame (Run 0x004600B0): a disabled one's time holds, and one whose minlod is above
    /// the detail.
    #[test]
    fn effect_time_holds_where_the_effect_does_not_run() {
        let mut effects = FrameEffects::default();
        effects
            .first
            .push(Instance::new(named("off", 0, 0, false), Owner::Game));
        effects
            .first
            .push(Instance::new(named("high", 0, 3, false), Owner::Game));
        effects.detail = 2;
        effects.set_enabled((List::First, 0), false);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.first[0].time, 0.0);
        assert_eq!(effects.first[1].time, 0.0);
        effects.set_enabled((List::First, 1), false);
        effects.set_enabled((List::First, 1), true);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.first[1].time, 0.0);
    }

    /// backbuffer_width and backbuffer_height are the frame's own size (the driver's mode, 0x0045EF17, 0x0045EF68).
    #[test]
    fn the_back_buffer_size_is_the_frames() {
        let effects = FrameEffects::default();
        let i = Instance::new(named("x", 0, 0, false), Owner::Game);
        let mut out = Vec::new();
        effects.value_of(&i, &Source::Runtime(Runtime::BackBufferWidth), &mut out);
        effects.value_of(&i, &Source::Runtime(Runtime::BackBufferHeight), &mut out);
        assert_eq!(out, vec![PlannedValue::Width, PlannedValue::Height]);
    }

    /// scene_focalplane is the scene's focal plane (0x00BF2200, 0x0045EFB2).
    #[test]
    fn scene_focalplane_is_the_scenes() {
        let effects = FrameEffects::default();
        let i = Instance::new(named("x", 0, 0, false), Owner::Game);
        let mut out = Vec::new();
        effects.value_of(&i, &Source::Runtime(Runtime::FocalPlane), &mut out);
        assert_eq!(out, vec![PlannedValue::Literal(crate::render::dof::FOCAL_PLANE)]);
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
                PlannedValue::Literal(crate::render::dof::FOCAL_PLANE),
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

    /// A cut's CutsceneEnableLevelFBEs off (`Load` 0x007E214E) leaves the area's list undrawn and its clocks still (`Draw` 0x00456C14);
    /// the other two lists run on, and the teardown's 1 gives it back.
    #[test]
    fn the_area_list_has_its_own_switch() {
        /// Fixture: the layers of the two effects, and a `minlod` any detail passes.
        const AREA_LAYER: i32 = 20;
        const MANAGER_LAYER: i32 = 1;
        const ANY_DETAIL: i32 = 0;
        let mut effects = FrameEffects::default();
        effects.area.push(Instance::new(
            named("da_hsvmatrix", AREA_LAYER, ANY_DETAIL, false),
            Owner::Game,
        ));
        effects.first.push(Instance::new(
            named("da_copybackbuffer", MANAGER_LAYER, ANY_DETAIL, false),
            Owner::Game,
        ));
        effects.area[0].enabled = true;
        effects.first[0].enabled = true;
        effects.set_area_enabled(false);
        effects.begin_frame(1.0, false);
        assert_eq!((effects.area[0].time, effects.first[0].time), (0.0, 1.0));
        assert!(!effects.area_enabled);
        effects.set_area_enabled(true);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.area[0].time, 1.0);
    }

    /// A cut's action lives while given, each its own instance, enabled by its actor.
    #[test]
    fn a_cuts_effects() {
        let mut effects = FrameEffects::default();
        effects
            .library
            .insert("da_dof".to_owned(), Some(named("da_dof", 5, 0, false)));
        let live = CutEffect {
            actor: 1,
            action: 2,
            effect: "da_dof".to_owned(),
            enabled: true,
            floats: vec![("Value".to_owned(), 0.5)],
            vectors: Vec::new(),
        };
        effects.set_cut_effects(std::slice::from_ref(&live));
        assert_eq!(effects.last.len(), 1);
        assert_eq!(effects.last[0].get("Value"), 0.5);
        let off = CutEffect { enabled: false, ..live };
        effects.set_cut_effects(std::slice::from_ref(&off));
        assert_eq!(effects.last.len(), 1);
        assert!(!effects.last[0].enabled);
        effects.set_cut_effects(&[]);
        assert!(effects.last.is_empty());
    }
}
