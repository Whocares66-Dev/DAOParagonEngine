//! The frame effects' three lists and what runs of them each frame (#358, #32; dev/FRAME_EFFECTS.md): which effects run,
//! in what order, with what values. An effect's file made ready is a [`Program`]; what reads the file and compiles it is
//! the host's ([`EffectFiles`]), as is the drawing of the [`FramePlan`].
//!
//! - **The three lists** ([`FrameEffects`]), run in this order at the program's `trigger endframe` (TriggerEvent
//!   0x00456E70): the manager 0x00C1EAB0, what materials name and effects require (`requires`, queued by 0x00457AA0 and
//!   added by 0x004578D0 at 0x004574DF: da_distortion, named by DistortionMaskDiffuse.mat, one of the materials the
//!   renderer loads at its start, and through it da_copybackbuffer, so the back buffer's copy is fresh on every area), the
//!   area's own list (`area+0x5F4`, the `.arl`'s), then the manager 0x00C1EAC4, what the game switches on itself (the
//!   GUI's blur 0x0064C630, a conversation's and a cut's da_dof). So da_dof and da_blurdesaturate run after the area's
//!   da_hsvmatrix, whatever their layers.
//! - **Each list is sorted by layer** with the game's sort (0x00456900): ties come out reversed, so an `.arl`'s da_bloom
//!   and da_fade draw da_fade first, as a frame capture of the Fade saw (#206).
//! - **An effect runs** (0x00456C10, 0x004600B0) when available or the frame effects are on (byte 0x00C1E8B5,
//!   VideoOptions.EnableFrameBufferEffects), it is enabled, and its `minlod` is not above the detail setting (0x00BF22C8).
//! - **Its values**: a float set from an `.arl` is not clamped (LoadFBEffectFromGFF 0x00457DF0 calls SetValue 0x0045ED90,
//!   as the engine's own sets do); only a file's own `value` is, by a range written before it (SetAttribute 0x0045DDE0).
//!   `effect_time` counts real seconds since the effect was switched on, unclamped (0x0045EEE0). An area made current
//!   eases its effects' floats from the old area's same-named ones over 2 s (0x0067E392, BlendValuesFrom 0x00456EE0,
//!   0x00AE1998; the ramp 0x0045E0C0, 0x0045F080), and a ramp moves only while its effect runs.
//!
//! INFERRED (#169): an effect required stays on once loaded (nothing Paragon runs disables its dependents, 0x0045FAE0);
//! an instance of a cut or a conversation is sorted as it is added, where only the GUI blur's Add (0x0064C9FE) was read
//! to pass the sort; the blur is switched off (ScreenFade mode 2, GUIBookback::Close 0x007170A5) 1 s into its fade-out,
//! when it draws nothing.

use super::{Float, Ramp, Runtime, sort_by_layer};
use crate::rendering::frame_target::{self, Created, SharedTargets};
use std::collections::HashMap;
use std::sync::Arc;

/// The least difference that starts a ramp (0x0045EDC0).
pub const RAMP_LEAST: f32 = 1e-6;
/// 0x00AE1998: the seconds an area's effects ease from the area before's.
pub const AREA_BLEND_SECONDS: f32 = 2.0;

/// A surface a step draws to or copies.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    BackBuffer,
    Target(Arc<str>),
}

/// A texture a draw reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Texture {
    None,
    Target(Arc<str>),
    SaturateMask,
    EffectMask,
    Curve,
}

/// Where a parameter takes its value from when its filter runs (the assignment parser 0x00460590).
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Literal(f32),
    Float(usize),
    Vector(usize),
    Runtime(Runtime),
    TargetSize(Arc<str>, bool),
}

/// A filter's `run`: a semantic drawn over the full-screen quad (FBIRunSemantic 0x0045D890).
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<Source>,
}

/// A step of an effect's `EndFrame` stage.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Copy { source: Surface, destination: Surface },
    Draw(Draw),
}

/// A render target an effect names, sized by its attributes: a shared one is shared by name between effects
/// (0x00458E50), any other is each instance's own (FBRenderTargetResource::Create 0x00461C00).
#[derive(Clone, Debug, PartialEq)]
pub struct TargetSize {
    pub name: Arc<str>,
    pub width: String,
    pub height: String,
    /// `shared="true"`, either word in any case (flag 0x10, ParseAttribute 0x00461640).
    pub shared: bool,
    /// Whether the target makes a texture of its own: it gives a `format`, or a `depth` other than `backbuffer` (flags 1
    /// and 2, ParseAttribute 0x00461640, tested by Create 0x00461C00 at 0x00461C5E).
    pub own_texture: bool,
}

/// A load's own copy of a program read. The engine reads the file anew at each load (LoadEffectFile 0x0045F1D0 makes a
/// builder each time, 0x0045F28C), so FBRenderTargetResource::Create 0x00461C00 runs for each load's own resources: a
/// shared target is the one registered under its name at the file's reading (adopted at 0x00461C54), and an unshared
/// one, never registered (0x00461DC6), makes a texture of its own (0x00461D03), which only that load's instance draws
/// into and reads. The copy has each unshared target renamed to its own texture's name throughout.
pub fn loaded(program: Arc<Program>, shared_targets: &mut SharedTargets) -> Arc<Program> {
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
pub struct FloatResource {
    pub name: String,
    pub value: f32,
}

/// An effect's file made ready.
#[derive(Clone, Debug)]
pub struct Program {
    pub id: String,
    pub layer: i32,
    pub min_lod: i32,
    pub available: bool,
    pub floats: Vec<FloatResource>,
    pub vectors: Vec<(String, [f32; 4])>,
    pub requires: Vec<String>,
    pub targets: Vec<TargetSize>,
    pub steps: Vec<Step>,
}

/// Who holds an instance in the last list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Game,
    Book,
    Dialogue,
    Cut(usize, usize),
}

/// An effect in a list: its values live, as a `FrameBufferEffect` holds them.
#[derive(Debug)]
pub struct Instance {
    pub program: Arc<Program>,
    pub floats: Vec<Float>,
    pub vectors: Vec<[f32; 4]>,
    pub enabled: bool,
    /// `effect_time`.
    pub time: f32,
    /// The runtime resource's hold (+0x3C): while set no event moves `effect_time` (`FBEclipseResource::OnEvent` 0x0045EEE0
    /// tests it first, 0x0045EEE6), neither the frame's seconds nor a Start's 0. A cut's action sets it on its effect's
    /// runtime `Time` (the constructor 0x007DBB60 at 0x007DC038), which then holds what the action's update wrote.
    pub time_held: bool,
    pub owner: Owner,
}

impl Instance {
    pub fn new(program: Arc<Program>, owner: Owner) -> Self {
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
            time_held: false,
            owner,
        }
    }

    pub fn float_at(&self, name: &str) -> Option<usize> {
        self.program.floats.iter().position(|f| f.name == name)
    }

    /// SetValue 0x0045ED90, by SetFloatParameter 0x0045E5D0's exact lookup: at once, no clamp, a ramp stopped. A runtime
    /// `Time` is written directly (kind 5 at +0x30, ScreenFade 0x0064C420's and the cut's).
    pub fn set_value(&mut self, name: &str, value: f32) {
        if let Some(at) = self.float_at(name) {
            self.floats[at] = Float { value, ramp: None };
        } else if name == "Time" {
            self.time = value;
        }
    }

    /// An `.arl`'s value (LoadFBEffectFromGFF 0x00457DF0 calls SetValue 0x0045ED90): as given, no clamp to the file's range;
    /// only a file's own `value` attribute is clamped (SetAttribute 0x0045DDE0, see `float_default`).
    pub fn set_from_layout(&mut self, name: &str, value: f32) {
        if let Some(at) = self
            .program
            .floats
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(name))
        {
            self.floats[at] = Float { value, ramp: None };
        }
    }

    pub fn get(&self, name: &str) -> f32 {
        self.float_at(name).map_or(0.0, |at| self.floats[at].get_value())
    }

    /// FBFloat32Resource::BlendFrom 0x0045EDC0 (FrameBufferEffect::BlendFrom 0x0045F8A0 walks the resources): from the other's current value to this one's, where they differ.
    pub fn blend_from(&mut self, other: &Instance, duration: f32) {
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

/// The dialogue's depth of field's values, conversation_dof_values: m2da_base 203, the merged table
/// `GdaStore::FindTable` gives (`PUSH 0xcb` at 0x0068FB40).
pub const DOF_VALUES_TABLE: i32 = 0xCB;

/// The column of [`DOF_VALUES_TABLE`] whose negative cell marks the dialogue's row (the string at 0x00B0E488).
pub const DOF_FOCUS_DISTANCE: &str = "FocusDistance";

/// The names of the da_dof floats the dialogue sets, conversation_dof_parameters: m2da_base 204, the merged table
/// (`PUSH 0xcc` at 0x0068FC03).
pub const DOF_PARAMETERS_TABLE: i32 = 0xCC;

/// The column of [`DOF_PARAMETERS_TABLE`] that names a float (the string at 0x00AF4F00).
pub const DOF_PARAMETER: &str = "Parameter";

/// `GameModeDialog::InitDepthOfField` (0x0068FA70), from GameModeDialog's constructor: the values the dialogue's own
/// da_dof is given, once, each a float's name and its value, in the parameters' table's order.
/// - The dialogue's row is the first of [`DOF_VALUES_TABLE`]'s `value_rows` rows, by index in the merged table's row
///   vector (0 up, `ADD EDI,0x1` at 0x0068FBEC; the host's rows sorted by ID), whose [`DOF_FOCUS_DISTANCE`] reads (the
///   float getter by row index, slot +0x34, at 0x0068FBD2) and is below 0 (`FLDZ; FCOMP; TEST AH,0x41` at 0x0068FBD8:
///   0 and NaN are not); none where no row is. `value`: that getter, by row index and column name.
/// - Each of `parameters`, the [`DOF_PARAMETER`] cells of [`DOF_PARAMETERS_TABLE`] in its rows' order (the string getter,
///   slot +0x30, at 0x0068FCAD; a row with none is passed over), is set to the dialogue's row's cell in the column so
///   named, in any case (lowered and hashed, 0x0068FCC0 to 0x0068FCE1), where that cell reads (0x0068FCEE). With no
///   dialogue's row (-1, 0x0068FB45) no cell reads and nothing is set: the effect is still there, enabled, with its
///   file's values (`SetEnabled(true)` at 0x0068FB32).
///
/// The value is put by the name as the parameters' table spells it (`FindResource` 0x004602D0 at 0x0068FD16, an exact
/// map lookup) and by `SetValue` 0x0045ED90, unclamped: [`FrameEffects::set_dialogue`] through [`Instance::set_value`].
///
/// Left: the exe loads da_dof's file here (`LoadFrameBufferEffects` 0x004558F0) and keeps the first instance (+0x2CC);
/// with no such file it does nothing more (0x0068FB2A), which is `set_dialogue`'s missing program here. The cast to a
/// float resource (`__RTDynamicCast` at 0x0068FD36) is null for a name of another kind of resource and SetValue would
/// write through it; the shipped parameters' table names da_dof's floats only. The table store's global (0x00C1D090)
/// and `FindTable` loading a worksheet on first use (0x004DF580) are the host's tables; the row count asked again on
/// each pass (slot +0x14, 0x0068FBEF, 0x0068FD57) is one count here, the tables not changing under the walk.
pub fn init_depth_of_field(
    value_rows: usize,
    value: impl Fn(usize, &str) -> Option<f32>,
    parameters: impl IntoIterator<Item = String>,
) -> Vec<(String, f32)> {
    let row = (0..value_rows).find(|&row| value(row, DOF_FOCUS_DISTANCE).is_some_and(|f| f < 0.0));
    parameters
        .into_iter()
        .filter_map(|name| {
            let v = value(row?, &name)?;
            Some((name, v))
        })
        .collect()
}

/// An AFBE action's effect this frame (0x007D4500): its parameters as its file gives them, its curves at this frame's time,
/// its own time, and whether its actor enables it.
#[derive(Clone, Debug, Default)]
pub struct CutEffect {
    pub actor: usize,
    pub action: usize,
    pub effect: String,
    pub enabled: bool,
    /// tLocal: the cut's time less the action's start.
    pub time: f32,
    /// The action's parameter list (field 0x1592), in the file's order.
    pub parameters: Vec<CutParameter>,
    /// Each of the action's curves at this frame (`Action::EvalCurve` 0x007D30B0, the curve at start + tLocal), by number.
    pub curves: Vec<f32>,
}

/// One element of an AFBE action's parameter list, as the constructor 0x007DBB60 reads it: its name (0x1593), its value
/// (0x1594), the curve that moves it (0x1595, none for the byte 0xFF) and, for a vector, its element (0x1596).
#[derive(Clone, Debug, Default)]
pub struct CutParameter {
    pub name: String,
    pub value: f32,
    pub curve: Option<usize>,
    pub element: Option<usize>,
}

/// A vector parameter's curve slot the file did not fill: the map's new value is all zero (`ParameterSet` 0x007D99B0 built
/// from six zero dwords, 0x007DBCC7), so its curve byte is 0, not none, and `Update` evaluates curve 0 for it.
const UNLISTED_ELEMENT_CURVE: Option<usize> = Some(0);

/// `ActionFrameBufferEffect::Update` 0x007D4500 on its effect's values, as its constructor 0x007DBB60 sorted the parameters:
/// - A parameter naming a float of the effect (kind 3, 0x007DBE11) is set each frame, in the file's order, to its curve
///   at the frame where it has one, else its value (0x007D45B7 to 0x007D466A, SetValue 0x0045ED90).
/// - Parameters naming a vector (kind 4, 0x007DBE1A) whose element is below 4 (0x007DBE4F) are gathered by name: each
///   puts its value at its element and its curve in that element's slot; an element none lists is 0 with curve 0
///   ([`UNLISTED_ELEMENT_CURVE`]). Each frame the vector is written whole (0x007D4770): its values, and for each slot with
///   a curve, the curve's value put at the element the curve's number names (0x007D471D), not at the slot's.
/// - Any other name, or a vector's element of 4 or more, is not kept.
/// - Then the effect's `Time` is the action's own time (0x007D4782 to 0x007D47AA): a float through SetValue, a runtime
///   `Time` written directly, where it stays until the next update ([`Instance::time_held`]).
///
/// Left: a vector's slot whose curve is numbered 4 or more. The exe stores that curve's value past the four elements
/// (0x007D471D): number 4 over the slots' own curve bytes, 5 over the stack cookie and 6 over the return address (the
/// process ends), 8 over tLocal. No element is written for it here.
fn action_frame_buffer_effect_update(instance: &mut Instance, effect: &CutEffect) {
    let curve = |c: usize| effect.curves.get(c).copied().unwrap_or(0.0);
    for p in &effect.parameters {
        if instance.float_at(&p.name).is_some() {
            instance.set_value(&p.name, p.curve.map_or(p.value, curve));
        }
    }
    let mut vectors: Vec<(usize, [f32; 4], [Option<usize>; 4])> = Vec::new();
    for p in &effect.parameters {
        let Some(element) = p.element.filter(|e| *e < 4) else {
            continue;
        };
        let Some(at) = instance.program.vectors.iter().position(|(n, _)| *n == p.name) else {
            continue;
        };
        let set = match vectors.iter().position(|(v, ..)| *v == at) {
            Some(k) => &mut vectors[k],
            None => {
                vectors.push((at, [0.0; 4], [UNLISTED_ELEMENT_CURVE; 4]));
                vectors.last_mut().expect("pushed")
            }
        };
        set.1[element] = p.value;
        set.2[element] = p.curve;
    }
    for (at, values, curves) in vectors {
        let mut out = values;
        for c in curves.into_iter().flatten().filter(|c| *c < 4) {
            out[c] = curve(c);
        }
        instance.vectors[at] = out;
    }
    instance.set_value("Time", effect.time);
}

/// `FrameBufferEffects::BlendValuesFrom` 0x00456EE0: each effect of the list, in order, eases its floats over `t` from the
/// effect `FrameBufferEffects::Find` 0x00456CA0 gives in the other list (the first whose name equals its own without
/// regard to case); an effect the other list lacks is left as it is. `FrameBufferEffect::BlendFrom` 0x0045F8A0 then blends
/// only when the two names are exactly equal (`std::operator==` at 0x0045F8C1), so a first match that differs in case
/// blends nothing, though an exact one follows it.
///
/// Left: the return on a null `other` (0x00456EE5), the game's state before any area's list was made current
/// (`CCArea::SelectFrameBufferEffects` 0x0067E350); here that is an empty `other`, which blends nothing either.
pub fn blend_values_from(list: &mut [Instance], other: &[Instance], t: f32) {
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

/// The blur behind the book's effect file (the string at 0x00B06B7C, `ScreenFade::CreateEffects` 0x0064C8B9).
pub const BLUR_EFFECT: &str = "da_blurdesaturate";

/// ScreenFade's state +0x10 for off (`SetBlurState` 0x0064C420 mode 2).
pub const BLUR_OFF: u8 = 2;

/// The area's list's place among the three lists, in the order they run (0x00456E70).
pub const AREA_LIST: usize = 1;

/// One of the three lists, in the order they run (0x00456E70).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    First,
    Area,
    Last,
}

/// Where an instance sits: its list and its place in it.
pub type Slot = (List, usize);

/// `UpdateDependencies` 0x0045F870's flag bits (each tested on `BL` at 0x0045F87B, 0x0045F885 and 0x0045F891): 1 calls
/// `EnableDependencies` 0x0045F310, 2 calls `ReleaseRequirements` 0x0045FAE0, 4 calls `DetachFromRequirements` 0x0045F680.
/// `SetEnabled` 0x0045FA10 passes 1 on a rising edge (0x0045FA50) and 2 on a falling edge (0x0045FA34).
pub const UPDATE_ENABLE: u8 = 1;
/// See `UPDATE_ENABLE`: bit 2 (`0x02`).
pub const UPDATE_RELEASE: u8 = 0b10;

/// What reads an effect's file for the lists.
pub trait EffectFiles {
    /// `LoadEffectFile` (0x0045F1D0): the file `<name>.ffx.xml` read and made a program, its targets put through
    /// FBRenderTargetResource::Create 0x00461C00 as they are read (`shared_targets`); none where the game has no such
    /// file or it cannot be read. Asked once for a name: the lists keep what it answers.
    fn load_effect_file(&mut self, name: &str, shared_targets: &mut SharedTargets) -> Option<Arc<Program>>;
}

/// An area's row of areadata.gda as its da_hsvmatrix takes it (`CCArea::ApplyAreaDataGrade` 0x0067AFD0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub brightness: f32,
    pub contrast: f32,
    pub hue: f32,
    pub saturation: f32,
}

/// `scene_focalplane` as the exe's data holds it before any frame has cached a camera's far plane (the float at
/// 0x00BF2200).
pub const FOCAL_PLANE_AT_START: f32 = 1000.0;
/// The detail setting as the exe's data holds it at the start (the dword at 0x00BF22C8).
pub const DETAIL_AT_START: i32 = 2;

/// The game's frame effects: its three lists and the engine's values.
pub struct FrameEffects<F> {
    /// What reads an effect's file.
    pub files: F,
    /// The programs read, by their file's name in lower case; none for a name no file gave.
    pub library: HashMap<String, Option<Arc<Program>>>,
    /// The shared targets registered by name and the count of the textures made (0x00C1EA80, 0x00C1EDAC):
    /// FBRenderTargetResource::Create 0x00461C00's.
    pub shared_targets: SharedTargets,
    pub first: Vec<Instance>,
    pub area: Vec<Instance>,
    pub last: Vec<Instance>,
    /// The detail setting (0x00BF22C8) against an effect's `minlod`.
    pub detail: i32,
    /// 0x00C1E8B5: the frame effects on, as the options say.
    pub on: bool,
    /// The area's list's own switch (`FrameBufferEffects+0x10`, the byte `Draw` 0x00456C10 tests first at 0x00456C14, for
    /// the object 0x00C1E8B0 points to: the area's, `SelectFrameBufferEffects` 0x0067E350). 1 from the constructor
    /// (0x0045730E), a cut's load stores its CutsceneEnableLevelFBEs there and its teardown a 1 (0x007E2149).
    pub area_enabled: bool,
    /// ApplicationTime (`g_graphics+0x40`): seconds from the start, held while paused.
    pub application_time: f64,
    /// FrameTime (`g_graphics+0x3C`): the last frame's real seconds, paused or not (0x0052AE8B).
    pub frame_time: f32,
    /// The scene camera's near plane, which the host caches beside the focal plane.
    pub near: f32,
    /// `scene_focalplane` (g_sceneFocalPlane 0x00BF2200): the scene camera's far plane as last cached
    /// (`Renderer::CacheFrameParameters` 0x00455D50), kept as it was in a frame with no camera.
    pub focal_plane: f32,
    /// ScreenFade's state +0x10: 0 in, 1 out, 2 off.
    pub book_state: u8,
}

impl<F: Default> Default for FrameEffects<F> {
    fn default() -> Self {
        Self {
            files: F::default(),
            library: HashMap::new(),
            shared_targets: SharedTargets::default(),
            first: Vec::new(),
            area: Vec::new(),
            last: Vec::new(),
            detail: DETAIL_AT_START,
            on: true,
            area_enabled: true,
            application_time: 0.0,
            frame_time: 0.0,
            near: crate::camera::AREA_NEAR,
            focal_plane: FOCAL_PLANE_AT_START,
            book_state: BLUR_OFF,
        }
    }
}

/// A value a draw's uniform takes when the frame's size is known (frame_draw.rs).
#[derive(Clone, Debug, PartialEq)]
pub enum PlannedValue {
    Literal(f32),
    Width,
    Height,
    TargetWidth(Arc<str>),
    TargetHeight(Arc<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedDraw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<PlannedValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlannedStep {
    Copy { source: Surface, destination: Surface },
    Draw(PlannedDraw),
}

/// This frame's effects, for what draws them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FramePlan {
    pub targets: Vec<TargetSize>,
    pub steps: Vec<PlannedStep>,
}

impl<F: EffectFiles> FrameEffects<F> {
    /// An effect loaded by its file's name, for one instance: the file is read once and kept
    /// ([`EffectFiles::load_effect_file`]), and each load has its own unshared targets ([`loaded`]).
    pub fn program(&mut self, name: &str) -> Option<Arc<Program>> {
        let key = name.to_ascii_lowercase();
        let read = if let Some(found) = self.library.get(&key) {
            found.clone()
        } else {
            let read = self.files.load_effect_file(name, &mut self.shared_targets);
            self.library.insert(key, read.clone());
            read
        };
        read.map(|program| loaded(program, &mut self.shared_targets))
    }

    /// What a program requires, loaded into the first list once (0x004578D0 → 0x004574DF, re-sorted at 0x00457571), and on.
    /// `ProcessFBEffectRequests` 0x004578D0 takes the queue from its last request to its first (the index counting down
    /// from the count less one, 0x00457989, to 0, 0x00457A48), so the last `requires` an effect's file writes is loaded
    /// and sorted in first; each one's own requirements are loaded before it (LoadFrameBufferEffects 0x004558F0 processes
    /// the requests its file queued before MergeLoadedFBEffects 0x00457430 adds it at 0x004579FD).
    ///
    /// Left: the list of requested file names (0x00C1EB08, written at 0x004579E3 before the load and asked by
    /// IsFBEffectFileLoaded 0x00456280). For a file that gave its effect it says what the first list says, and for one
    /// that gave none `program` keeps the miss, so neither is read twice; it differs only on a circular `requires`, which
    /// the exe ends there and this would follow without end. The one chain recorded for the shipped files is da_distortion
    /// requiring da_copybackbuffer (the module's doc), which is not circular. The other effects of a file holding several
    /// (0x00457430 adds each): the reader gives one effect a file, named after it. The default element read for an index
    /// past the queue (0x004579AC), which the count read at 0x00457989 and 0x00457A12 rules out, and the null queue of a
    /// failed allocation (0x0045795D).
    pub fn load_requirements(&mut self, program: &Program) {
        for name in program.requires.iter().rev() {
            if self.first.iter().any(|i| i.program.id.eq_ignore_ascii_case(name)) {
                continue;
            }
            if let Some(required) = self.program(name) {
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
    pub fn load_named_by_material(&mut self, name: &str) {
        // FindFrameBufferEffect 0x00456E60: the first list (0x00C1EAB0), by name without regard to case.
        let found = |first: &[Instance]| first.iter().position(|i| i.program.id.eq_ignore_ascii_case(name));
        if found(&self.first).is_none()
            && let Some(program) = self.program(name)
        {
            self.load_requirements(&program.clone());
            let mut instance = Instance::new(program, Owner::Game);
            instance.enabled = false;
            self.first.push(instance);
            sort_by_layer(&mut self.first, |i| i.program.layer);
        }
        if let Some(at) = found(&self.first) {
            self.set_enabled((List::First, at), true);
        }
    }

    /// FrameBufferEffectManager::Add 0x00457400 on the last list, with the sort: every caller that adds to it passes 1 (the
    /// blur, the colour fade, a conversation's line, a cut's action), so it always sorts.
    pub fn add_last(&mut self, instance: Instance) {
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
    /// Each effect is its name and its `.arl` values.
    ///
    /// Left: the file's own reading, which is DAOLib's layout reader's and gives this one list. That is the size and
    /// `GFF ` `V4.0` checks (0x004582D3 to 0x004582F5), the list field without a list (0x00458394), and the root's single
    /// effect, field 0xBCF (0x00458325), which the exe takes instead of the list 0xBD2 and adds with the sort
    /// (0x0045835D): the reader reads only 0xBD2, so a file holding 0xBCF needs it to hand that effect over as the one
    /// element, which sorted once ends the same.
    pub fn set_area<'a>(
        &mut self,
        effects: impl IntoIterator<Item = (&'a str, &'a [(String, f32)])>,
        grade: Option<&Grade>,
    ) {
        let mut area = Vec::new();
        for (effect, parameters) in effects {
            if let Some(program) = self.program(effect) {
                self.load_requirements(&program.clone());
                let mut instance = Instance::new(program, Owner::Game);
                for (name, value) in parameters {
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
    /// one has no matrix and no curve drawn. The matrix is the first of the list named so in any case (`Find` 0x00456CA0
    /// at 0x0067B03E); each value goes by `SetFloatParameter` 0x0067A1D0, the resource named exactly and set at once.
    ///
    /// Left: a row giving some of the four values and not the others (each `GetFloat` is tested alone, 0x0067B0C8 and
    /// after), since a row of areadata.gda has every column and is read whole; the null list (0x0067B019), which
    /// `CCArea::Load` 0x0068B1B0 never has and is here an empty list with no matrix; a resource of the name that is not
    /// a float (0x0067A22F), the four being floats of the program; and the row's curve name kept at +0x6B8
    /// (0x0067B08C), which is `set_current_frame_effects_curve`'s.
    pub fn apply_grade(&mut self, grade: Option<&Grade>) {
        let Some(grade) = grade else { return };
        if let Some(matrix) = self.find_area("da_hsvmatrix") {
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

    /// The frame effects' part of `CClientOptions::ApplyChangedOptions` (0x005E1370), given the two options as they now
    /// stand. A changed `VideoOptions.EnableFrameBufferEffects` (0x005E1A10, `JZ` over the store when unchanged) has its
    /// byte (the client option at +0x4C0, 0x005E1A1E) stored as the switch (0x005E1A23). Then a changed
    /// `VideoOptions.GraphicsDetailLevel` (0x005E1B65, `JZ` over the call when unchanged) goes through
    /// `SetGraphicsDetailLevel` (0x005E1B77), which stores the level (0x00458ED3, 0x00BF22C8). Nothing else writes either,
    /// so each holds the option last applied, and the option differing from it is the option changed. True where either
    /// was stored.
    pub fn apply_changed_options(&mut self, on: bool, detail: i32) -> bool {
        if on == self.on && detail == self.detail {
            return false;
        }
        self.on = on;
        self.detail = detail;
        true
    }

    /// The frame effects' switch is SSFBEffectsEnabled::IsEnabled's byte (0x0046F670, 0x00C1E8B5).
    pub fn runs(on: bool, detail: i32, instance: &Instance) -> bool {
        (on || instance.program.available) && instance.enabled && instance.program.min_lod <= detail
    }

    pub fn list(&self, list: List) -> &Vec<Instance> {
        match list {
            List::First => &self.first,
            List::Area => &self.area,
            List::Last => &self.last,
        }
    }

    pub fn instance(&self, (list, at): Slot) -> &Instance {
        &self.list(list)[at]
    }

    pub fn instance_mut(&mut self, (list, at): Slot) -> &mut Instance {
        match list {
            List::First => &mut self.first[at],
            List::Area => &mut self.area[at],
            List::Last => &mut self.last[at],
        }
    }

    /// The effects `at` requires: each its program's `requires` names, the one in the first list, where `load_requirements`
    /// put it (the manager 0x00C1EAB0, 0x004574DF). This is the exe's requirements vector (+0x74); the graph is these names
    /// and the lists, not a second copy of it.
    pub fn requirements(&self, at: Slot) -> Vec<Slot> {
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
    pub fn dependents_enabled(&self, required: &str, except: Slot) -> bool {
        [List::First, List::Area, List::Last].into_iter().any(|list| {
            self.list(list).iter().enumerate().any(|(k, i)| {
                (list, k) != except && i.enabled && i.program.requires.iter().any(|n| n.eq_ignore_ascii_case(required))
            })
        })
    }

    /// `FrameBufferEffect::SetEnabled` 0x0045FA10: the byte stored; nothing more if it did not change. On a rising edge the Start
    /// event (slot 4 with 0, Run 0x004600B0, whose BroadcastEvent puts `effect_time` to 0) then `UpdateDependencies(1)`
    /// (0x0045FA50). Run passes the event on where the byte is set (0x004600B3) and the effect's `minlod` is not above the
    /// detail setting (0x004600BF); unlike `Draw` (0x00456C10, [`Self::runs`]) it does not ask the frame effects' switch
    /// nor whether the effect is available, so the Start zeroes the time with the frame effects off too. On a falling edge
    /// the Stop event (slot 4 with 1, 0x0045FA2E) then `UpdateDependencies(2)` (0x0045FA34); Run finds the byte already
    /// cleared, so that event does nothing to port.
    pub fn set_enabled(&mut self, at: Slot, enabled: bool) {
        let detail = self.detail;
        let was = std::mem::replace(&mut self.instance_mut(at).enabled, enabled);
        if enabled == was {
            return;
        }
        if enabled {
            let instance = self.instance_mut(at);
            if instance.program.min_lod <= detail && !instance.time_held {
                instance.time = 0.0;
            }
            self.update_dependencies(at, UPDATE_ENABLE);
        } else {
            self.update_dependencies(at, UPDATE_RELEASE);
        }
    }

    /// `UpdateDependencies` 0x0045F870: bit 1, then bit 2, each its own call (bit 4 is `dependents_enabled`'s note).
    pub fn update_dependencies(&mut self, at: Slot, flags: u8) {
        if flags & UPDATE_ENABLE != 0 {
            self.enable_dependencies(at);
        }
        if flags & UPDATE_RELEASE != 0 {
            self.release_requirements(at);
        }
    }

    /// `EnableDependencies` 0x0045F310: each requirement not enabled (0x0045F355) is given `SetEnabled(true)` and
    /// `UpdateDependencies(1)`, which recurses; nothing is switched off.
    pub fn enable_dependencies(&mut self, at: Slot) {
        for required in self.requirements(at) {
            if !self.instance(required).enabled {
                self.set_enabled(required, true);
                self.update_dependencies(required, UPDATE_ENABLE);
            }
        }
    }

    /// `ReleaseRequirements` 0x0045FAE0: each requirement no other dependent has enabled (0x0045FB97) is given
    /// `SetEnabled(false)` and `UpdateDependencies(2)`.
    pub fn release_requirements(&mut self, at: Slot) {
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
    pub fn find_area(&mut self, effect: &str) -> Option<&mut Instance> {
        self.area.iter_mut().find(|i| i.program.id.eq_ignore_ascii_case(effect))
    }

    /// `find_area`'s place.
    pub fn area_slot(&self, effect: &str) -> Option<Slot> {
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

    /// `ScreenFade::CreateEffects` 0x0064C630, from `CClientExoApp::Initialize` 0x005DB7F0: [`BLUR_EFFECT`] loaded
    /// (LoadFrameBufferEffects 0x004558F0 at 0x0064C8E0, its requirements into the first list), switched off
    /// (`SetEnabled(false)` at 0x0064C9F4 on an effect that starts off, so no edge) and added to the last list with the
    /// sort (Add 0x00457400 with 1, 0x0064C9FB). No file, no blur (0x0064C94B).
    ///
    /// Left: the colour fade (da_colorfade, 0x0064C665 to 0x0064C89B) is loaded, given its colours and TimeToFade and
    /// switched on, but put in no list: its value stays 0 in the shipped game ([`crate::gui::mode_effects::ColorFade`]), so it
    /// is never drawn. The resources cached for SetBlurState (+0x4, +0x8, +0xC) are found by name where they are used.
    /// With no da_colorfade file the exe returns before the blur (0x0064C70F): the install has the file. An effect
    /// already made is not made again (0x0064C65F, 0x0064C8A3): `CClientExoApp::Initialize` calls this once.
    pub fn create_effects(&mut self) {
        if let Some(program) = self.program(BLUR_EFFECT) {
            let mut blur = Instance::new(program, Owner::Book);
            blur.enabled = false;
            self.add_last(blur);
        }
    }

    pub fn book(&mut self) -> Option<&mut Instance> {
        self.last.iter_mut().find(|i| i.owner == Owner::Book)
    }

    pub fn book_slot(&self) -> Option<Slot> {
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

    /// The blur behind the book on the interface's switches, given whether a book screen is up (`book_up`) and whether the
    /// book's back scene 0x3B is shown (`back_up`), with their values at the last call kept by the caller: a book screen
    /// coming up or going fades the blur in or out (`SetShowBookBack` 0x0060B1A0, mode 0 or 1 at 0x0060B1EF), and the back
    /// scene's close turns it off (`GUIBookback::Close` 0x00717090, mode [`BLUR_OFF`] at 0x007170A5), at the end of the
    /// book's outro (`HideBookBack` 0x00717120).
    pub fn book_blur(&mut self, book_up: bool, was_up: &mut bool, back_up: bool, was_back: &mut bool) {
        if book_up != *was_up {
            *was_up = book_up;
            self.set_blur_state(u8::from(!book_up));
        }
        if *was_back && !back_up {
            self.set_blur_state(BLUR_OFF);
        }
        *was_back = back_up;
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
    /// parameter set each frame (`action_frame_buffer_effect_update`), enabled by its actor, removed once no longer live
    /// (0x007D47DB). An effect whose `Time` is the runtime one has it held (0x007DC038): only the update moves it.
    ///
    /// An action whose effect's file is not found has no effect (+0x28 null, 0x007D4516) and does nothing.
    pub fn set_cut_effects(&mut self, effects: &[CutEffect]) {
        self.last
            .retain(|i| !matches!(i.owner, Owner::Cut(a, x) if !effects.iter().any(|e| e.actor == a && e.action == x)));
        for effect in effects {
            let owner = Owner::Cut(effect.actor, effect.action);
            if !self.last.iter().any(|i| i.owner == owner)
                && let Some(program) = self.program(&effect.effect)
            {
                let mut instance = Instance::new(program, owner);
                instance.time_held = instance.float_at("Time").is_none();
                self.add_last(instance);
            }
            if let Some(at) = self.last.iter().position(|i| i.owner == owner) {
                self.set_enabled((List::Last, at), effect.enabled);
                action_frame_buffer_effect_update(&mut self.last[at], effect);
            }
        }
    }

    /// The frame's start for every effect that runs (Run 0x004600B0's BroadcastEvent): `effect_time` adds the frame's real
    /// seconds (0x0045EEE0), a ramp its own (0x0045F4B0). ApplicationTime adds them too, held while the game is paused
    /// (0x0052AE80, 0x005D55E3); a cutscene doesn't hold it (0x00692B5B), and Paragon's doesn't pause Time<Virtual>.
    pub fn begin_frame(&mut self, real: f32, paused: bool) {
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
                if !instance.time_held {
                    instance.time += real;
                }
                for float in &mut instance.floats {
                    if let Some(ramp) = float.ramp.as_mut()
                        && !ramp.advance(real)
                    {
                        float.ramp = None;
                    }
                }
            }
        }
    }

    /// The source's value in an instance, now.
    pub fn value_of(&self, instance: &Instance, source: &Source, out: &mut Vec<PlannedValue>) {
        let literal = match source {
            Source::Literal(v) => *v,
            Source::Float(at) => instance.floats[*at].get_value(),
            Source::Vector(at) => {
                out.extend(instance.vectors[*at].map(PlannedValue::Literal));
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
    pub fn plan(&self) -> FramePlan {
        let mut plan = FramePlan::default();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A host with no files: a test's programs are put in the library, or made by hand.
    #[derive(Default)]
    struct NoFiles;

    impl EffectFiles for NoFiles {
        fn load_effect_file(&mut self, _name: &str, _shared_targets: &mut SharedTargets) -> Option<Arc<Program>> {
            None
        }
    }

    type Effects = FrameEffects<NoFiles>;

    use super::super::{float_default, parse_size};

    /// Fixture: an `effect_time` the edge test expects kept or reset.
    const FIXTURE_TIME: f32 = 3.0;

    fn ramp(from: f32, duration: f32, elapsed: f32) -> Ramp {
        Ramp {
            from,
            duration,
            elapsed,
        }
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

    /// The blur behind the book, off, with the two floats ScreenFade drives.
    fn book_effects() -> Effects {
        let mut effects = Effects::default();
        let program = Arc::new(Program {
            id: "da_blurdesaturate".to_owned(),
            layer: 0,
            min_lod: 0,
            available: true,
            floats: ["FadeDirection", "FadeOutStart"]
                .map(|name| FloatResource {
                    name: name.to_owned(),
                    value: 0.0,
                })
                .to_vec(),
            vectors: Vec::new(),
            requires: Vec::new(),
            targets: Vec::new(),
            steps: Vec::new(),
        });
        let mut blur = Instance::new(program, Owner::Book);
        blur.enabled = false;
        effects.last.push(blur);
        effects
    }

    /// `GUIBookback::Close` (0x00717090) turns the blur off (SetBlurState mode 2, 0x007170A5) at the back's close, and not
    /// before: faded out and past its 1 s, it stays on until then.
    #[test]
    fn close_0x00717090_turns_the_blur_off_at_the_close() {
        let mut e = book_effects();
        let (mut was_up, mut was_back) = (false, false);
        e.book_blur(true, &mut was_up, true, &mut was_back);
        assert!(e.last[0].enabled);
        e.begin_frame(0.5, false);
        e.book_blur(false, &mut was_up, true, &mut was_back);
        assert_eq!(e.last[0].get("FadeDirection"), 1.0);
        e.begin_frame(0.5, false);
        e.begin_frame(1.5, false);
        e.book_blur(false, &mut was_up, true, &mut was_back);
        assert!(e.last[0].enabled, "no close yet: the blur stays");
        e.book_blur(false, &mut was_up, false, &mut was_back);
        assert!(!e.last[0].enabled);
        assert_eq!(e.book_state, BLUR_OFF);
    }

    /// `SetShowBookBack` (0x0060B1A0) ends in `SetBlurState(!show)` (SETZ 0x0060B1DB, JMP 0x0064C420): the book coming up
    /// fades the blur in (mode 0, enabled, FadeDirection 0), its going fades it out from the time now (mode 1).
    #[test]
    fn set_show_book_back_0x0060b1a0_blur_mode_is_not_show() {
        let mut e = book_effects();
        let (mut was_up, mut was_back) = (false, false);
        e.book_blur(true, &mut was_up, true, &mut was_back);
        assert_eq!(e.book_state, 0);
        assert!(e.last[0].enabled);
        assert_eq!(e.last[0].get("FadeDirection"), 0.0);
        e.begin_frame(0.5, false);
        e.book_blur(false, &mut was_up, true, &mut was_back);
        assert_eq!(e.book_state, 1);
        assert!(e.last[0].enabled, "a fade out, not off");
        assert_eq!(e.last[0].get("FadeDirection"), 1.0);
        assert_eq!(e.last[0].get("FadeOutStart"), e.last[0].time);
        // Up again: mode 0 fades it back in.
        e.book_blur(true, &mut was_up, true, &mut was_back);
        assert_eq!(e.book_state, 0);
        assert_eq!(e.last[0].get("FadeDirection"), 0.0);
    }

    /// While a book screen is up the back is held (no close): the blur keeps its fade-in state.
    #[test]
    fn close_0x00717090_none_while_the_book_is_up_keeps_the_blur() {
        let mut e = book_effects();
        let (mut was_up, mut was_back) = (false, false);
        e.book_blur(true, &mut was_up, true, &mut was_back);
        e.begin_frame(2.0, false);
        e.book_blur(true, &mut was_up, true, &mut was_back);
        assert!(e.last[0].enabled);
        assert_eq!(e.book_state, 0);
    }

    /// A second close with the blur off changes nothing (0x0064C51F skips SetEnabled at state 2): a blur enabled since by
    /// hand is not touched by mode 2 again, only stored.
    #[test]
    fn close_0x00717090_twice_does_nothing_more() {
        let mut e = book_effects();
        let (mut was_up, mut was_back) = (false, false);
        e.book_blur(true, &mut was_up, true, &mut was_back);
        e.book_blur(false, &mut was_up, true, &mut was_back);
        e.book_blur(false, &mut was_up, false, &mut was_back);
        assert!(!e.last[0].enabled);
        e.last[0].enabled = true;
        e.set_blur_state(BLUR_OFF);
        assert!(e.last[0].enabled);
        assert_eq!(e.book_state, BLUR_OFF);
        e.book_blur(false, &mut was_up, false, &mut was_back);
        assert!(e.last[0].enabled, "no fall of the back: no second close");
    }

    /// A program `id` with the four floats ApplyAreaDataGrade 0x0067AFD0 sets, named `names`, each at 0.5.
    fn graded(id: &str, names: [&str; 4]) -> Arc<Program> {
        Arc::new(Program {
            floats: names
                .map(|name| FloatResource {
                    name: name.to_owned(),
                    value: 0.5,
                })
                .to_vec(),
            ..Arc::unwrap_or_clone(named(id, 0, 0, true))
        })
    }

    const GRADE_FLOATS: [&str; 4] = ["Brightness", "Contrast", "Hue", "Saturation"];

    fn a_grade() -> Grade {
        Grade {
            brightness: 1.25,
            contrast: 1.5,
            hue: 4.0,
            saturation: 0.75,
        }
    }

    fn values(i: &Instance) -> [f32; 4] {
        GRADE_FLOATS.map(|n| i.get(n))
    }

    /// LoadFile 0x004582B0 runs first (0x0067B00F), so the row's values replace the `.arl`'s on the da_hsvmatrix it loaded.
    #[test]
    fn apply_area_data_grade_0x0067afd0_after_the_load_replaces_the_arl_values() {
        let mut e = Effects::default();
        e.library
            .insert("da_hsvmatrix".to_owned(), Some(graded("da_hsvmatrix", GRADE_FLOATS)));
        let arl = [("Brightness".to_owned(), 3.0), ("Hue".to_owned(), 9.0)];
        e.set_area([("da_hsvmatrix", &arl[..])], Some(&a_grade()));
        assert_eq!(values(&e.area[0]), [1.25, 1.5, 4.0, 0.75]);
    }

    /// Find 0x00456CA0 (0x0067B03E): the first of the area's list named da_hsvmatrix in any case.
    #[test]
    fn apply_area_data_grade_0x0067afd0_finds_the_first_matrix_in_any_case() {
        let mut e = Effects::default();
        e.area
            .push(Instance::new(graded("DA_HSVMatrix", GRADE_FLOATS), Owner::Game));
        e.area
            .push(Instance::new(graded("da_hsvmatrix", GRADE_FLOATS), Owner::Game));
        e.apply_grade(Some(&a_grade()));
        assert_eq!(values(&e.area[0]), [1.25, 1.5, 4.0, 0.75]);
        assert_eq!(values(&e.area[1]), [0.5; 4]);
    }

    /// No da_hsvmatrix in the list (0x0067B0A5): nothing is set.
    #[test]
    fn apply_area_data_grade_0x0067afd0_without_a_matrix_touches_nothing() {
        let mut e = Effects::default();
        e.area
            .push(Instance::new(graded("da_bloom", GRADE_FLOATS), Owner::Game));
        e.apply_grade(Some(&a_grade()));
        assert_eq!(values(&e.area[0]), [0.5; 4]);
    }

    /// The row's Brightness, Contrast, Hue and Saturation each go to the matrix's float of that name (0x0067B0DA,
    /// 0x0067B10E, 0x0067B142, 0x0067B176).
    #[test]
    fn apply_area_data_grade_0x0067afd0_sets_the_four_values() {
        let mut e = Effects::default();
        e.area
            .push(Instance::new(graded("da_hsvmatrix", GRADE_FLOATS), Owner::Game));
        let grade = Grade {
            brightness: 2.0,
            contrast: 3.0,
            hue: -20.0,
            saturation: 0.0,
        };
        e.apply_grade(Some(&grade));
        assert_eq!(e.area[0].get("Brightness"), 2.0);
        assert_eq!(e.area[0].get("Contrast"), 3.0);
        assert_eq!(e.area[0].get("Hue"), -20.0);
        assert_eq!(e.area[0].get("Saturation"), 0.0);
    }

    /// SetValue 0x0045ED90: the value at once, no clamp, a running ramp stopped.
    #[test]
    fn apply_area_data_grade_0x0067afd0_sets_at_once_stopping_a_ramp() {
        let mut e = Effects::default();
        e.area
            .push(Instance::new(graded("da_hsvmatrix", GRADE_FLOATS), Owner::Game));
        let at = e.area[0].float_at("Brightness").expect("brightness");
        e.area[0].floats[at] = Float {
            value: 0.5,
            ramp: Some(ramp(0.0, 2.0, 1.0)),
        };
        let grade = Grade {
            brightness: 40.0,
            ..a_grade()
        };
        e.apply_grade(Some(&grade));
        assert_eq!(e.area[0].floats[at].value, 40.0);
        assert!(e.area[0].floats[at].ramp.is_none());
        assert_eq!(e.area[0].get("Brightness"), 40.0);
    }

    /// FindResource 0x004602D0 names the resource exactly: a float in another case, or none, is not set.
    #[test]
    fn apply_area_data_grade_0x0067afd0_names_the_resources_exactly() {
        let mut e = Effects::default();
        e.area.push(Instance::new(
            graded("da_hsvmatrix", ["brightness", "Contrast", "HUE", "Other"]),
            Owner::Game,
        ));
        e.apply_grade(Some(&a_grade()));
        assert_eq!(e.area[0].get("brightness"), 0.5);
        assert_eq!(e.area[0].get("Contrast"), 1.5);
        assert_eq!(e.area[0].get("HUE"), 0.5);
        assert_eq!(e.area[0].get("Other"), 0.5);
    }

    /// No row for the area (GetFloat false at 0x0067B0C8 and after): the matrix keeps its values.
    #[test]
    fn apply_area_data_grade_0x0067afd0_without_a_row_keeps_the_values() {
        let mut e = Effects::default();
        e.area
            .push(Instance::new(graded("da_hsvmatrix", GRADE_FLOATS), Owner::Game));
        e.apply_grade(None);
        assert_eq!(values(&e.area[0]), [0.5; 4]);
    }

    /// Only da_hsvmatrix is graded: another area effect with the same floats keeps its own.
    #[test]
    fn apply_area_data_grade_0x0067afd0_grades_only_the_matrix() {
        let mut e = Effects::default();
        e.area.push(Instance::new(graded("da_tint", GRADE_FLOATS), Owner::Game));
        e.area
            .push(Instance::new(graded("da_hsvmatrix", GRADE_FLOATS), Owner::Game));
        e.apply_grade(Some(&a_grade()));
        assert_eq!(values(&e.area[0]), [0.5; 4]);
        assert_eq!(values(&e.area[1]), [1.25, 1.5, 4.0, 0.75]);
    }

    /// SetBlurState 0x0064C420 with no blur effect (this+0 null, 0x0064C42C): the mode is only stored.
    #[test]
    fn set_blur_state_with_no_effect_only_stores_the_mode() {
        let mut e = Effects::default();
        e.set_blur_state(0);
        assert_eq!(e.book_state, 0);
        e.set_blur_state(1);
        assert_eq!(e.book_state, 1);
        e.set_blur_state(BLUR_OFF);
        assert_eq!(e.book_state, BLUR_OFF);
    }

    /// Mode 0 from another state: SetEnabled(true) (0x0064C441), the rising edge's Start event putting the time to 0.
    #[test]
    fn set_blur_state_mode_0_enables_the_blur_from_time_0() {
        let mut e = book_effects();
        e.last[0].time = 7.0;
        e.set_blur_state(0);
        assert!(e.last[0].enabled);
        assert_eq!(e.last[0].time, 0.0);
        assert_eq!(e.book_state, 0);
    }

    /// Mode 0 from another state: FadeDirection (+0xc) set to 0 by SetValue (0x0064C475): at once, its ramp stopped.
    #[test]
    fn set_blur_state_mode_0_puts_the_direction_to_0_at_once() {
        let mut e = book_effects();
        e.book_state = 1;
        e.last[0].enabled = true;
        let at = e.last[0].float_at("FadeDirection").expect("direction");
        e.last[0].floats[at] = Float {
            value: 1.0,
            ramp: Some(ramp(0.5, 2.0, 1.0)),
        };
        e.set_blur_state(0);
        assert_eq!(e.last[0].floats[at].value, 0.0);
        assert!(e.last[0].floats[at].ramp.is_none());
        assert_eq!(e.last[0].get("FadeDirection"), 0.0);
        assert_eq!(e.book_state, 0);
    }

    /// Mode 0 while the state is 0 (0x0064C439): neither enabled nor the direction touched.
    #[test]
    fn set_blur_state_mode_0_again_changes_nothing() {
        let mut e = book_effects();
        e.book_state = 0;
        e.last[0].set_value("FadeDirection", 1.0);
        e.set_blur_state(0);
        assert!(!e.last[0].enabled);
        assert_eq!(e.last[0].get("FadeDirection"), 1.0);
        assert_eq!(e.book_state, 0);
    }

    /// Mode 0 on a blur still enabled (fading out): SetEnabled(true) has no edge, so the time goes on; only the
    /// direction is put to 0.
    #[test]
    fn set_blur_state_mode_0_while_fading_out_keeps_the_time() {
        let mut e = book_effects();
        e.set_blur_state(0);
        e.last[0].time = 0.25;
        e.set_blur_state(1);
        e.set_blur_state(0);
        assert!(e.last[0].enabled);
        assert_eq!(e.last[0].time, 0.25);
        assert_eq!(e.last[0].get("FadeDirection"), 0.0);
    }

    /// Mode 1 from another state: Time (+4) into FadeOutStart (+8), FadeDirection (+0xc) to 1 (0x0064C494-0x0064C517);
    /// enabled not touched.
    #[test]
    fn set_blur_state_mode_1_fades_out_from_the_time_now() {
        let mut e = book_effects();
        e.set_blur_state(0);
        e.last[0].time = 0.75;
        e.set_blur_state(1);
        assert_eq!(e.last[0].get("FadeOutStart"), 0.75);
        assert_eq!(e.last[0].get("FadeDirection"), 1.0);
        assert!(e.last[0].enabled);
        assert_eq!(e.book_state, 1);
        // From off, mode 1 does not enable it either.
        let mut off = book_effects();
        off.last[0].time = 2.0;
        off.set_blur_state(1);
        assert!(!off.last[0].enabled);
        assert_eq!(off.last[0].get("FadeOutStart"), 2.0);
        assert_eq!(off.last[0].get("FadeDirection"), 1.0);
    }

    /// Mode 1 while the state is 1 (0x0064C48E): the start of the fade out is kept.
    #[test]
    fn set_blur_state_mode_1_again_keeps_the_fade_out() {
        let mut e = book_effects();
        e.set_blur_state(0);
        e.last[0].time = 0.5;
        e.set_blur_state(1);
        e.last[0].time = 1.5;
        e.last[0].set_value("FadeDirection", 0.0);
        e.set_blur_state(1);
        assert_eq!(e.last[0].get("FadeOutStart"), 0.5);
        assert_eq!(e.last[0].get("FadeDirection"), 0.0);
        assert_eq!(e.book_state, 1);
    }

    /// Mode 2 from another state: SetEnabled(false) (0x0064C526); a second off is only stored (0x0064C522).
    #[test]
    fn set_blur_state_mode_2_turns_the_blur_off_once() {
        let mut e = book_effects();
        e.set_blur_state(0);
        e.set_blur_state(1);
        e.set_blur_state(BLUR_OFF);
        assert!(!e.last[0].enabled);
        assert_eq!(e.book_state, BLUR_OFF);
        e.last[0].enabled = true;
        e.set_blur_state(BLUR_OFF);
        assert!(e.last[0].enabled);
        assert_eq!(e.book_state, BLUR_OFF);
    }

    /// SetEnabled 0x0045FA10: the Start event (effect_time to 0) on a rising edge only; the falling edge's Stop finds the
    /// byte cleared (0x004600B3) and leaves the time.
    #[test]
    fn enabling_restarts_the_time_on_the_edge() {
        let mut effects = Effects::default();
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

    /// An effect `id` of minlod 0, not available, requiring `requires`.
    fn requiring(id: &str, requires: &[&str]) -> Arc<Program> {
        Arc::new(Program {
            requires: requires.iter().map(|&r| r.to_owned()).collect(),
            ..Arc::unwrap_or_clone(named(id, 0, 0, false))
        })
    }

    /// SetEnabled 0x0045FA10 stores the byte it is given (0x0045FA1C), each way and again over the same value.
    #[test]
    fn set_enabled_0x0045fa10_stores_the_byte() {
        let mut effects = Effects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        let at = (List::First, 0);
        for enabled in [false, false, true, true, false] {
            effects.set_enabled(at, enabled);
            assert_eq!(effects.first[0].enabled, enabled);
        }
    }

    /// An unchanged byte returns at once (0x0045FA23, 0x0045FA3F): no Start, and the requirements are neither enabled
    /// nor released.
    #[test]
    fn set_enabled_0x0045fa10_an_unchanged_byte_does_nothing_more() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("needing", &["needed"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("needed", 0, 0, false), Owner::Game));
        effects.area[0].time = FIXTURE_TIME;
        effects.first[0].enabled = false;
        effects.set_enabled((List::Area, 0), true);
        assert_eq!(effects.area[0].time, FIXTURE_TIME);
        assert!(!effects.first[0].enabled, "already on: nothing enabled");
        effects.area[0].enabled = false;
        effects.first[0].enabled = true;
        effects.set_enabled((List::Area, 0), false);
        assert!(effects.first[0].enabled, "already off: nothing released");
    }

    /// The Start's Run (0x004600B0) tests only the byte (0x004600B3) and minlod against the detail (0x004600BF), not the
    /// frame effects' switch nor the available byte, which are Draw's (0x00456C10): with the frame effects off an effect
    /// not available still has its time put to 0; one whose minlod is above the detail keeps its time.
    #[test]
    fn set_enabled_0x0045fa10_starts_by_minlod_alone_with_the_frame_effects_off() {
        let mut effects = Effects::default();
        let detail = effects.detail();
        effects.apply_changed_options(false, detail);
        effects
            .first
            .push(Instance::new(named("plain", 0, detail, false), Owner::Game));
        effects
            .first
            .push(Instance::new(named("high", 0, detail + 1, false), Owner::Game));
        for k in 0..2 {
            effects.first[k].time = FIXTURE_TIME;
            effects.set_enabled((List::First, k), false);
            effects.set_enabled((List::First, k), true);
        }
        assert_eq!(effects.first[0].time, 0.0);
        assert_eq!(effects.first[1].time, FIXTURE_TIME);
    }

    /// A rising edge's UpdateDependencies(1) (0x0045FA50) switches on what the effect requires, the Start's time with it.
    #[test]
    fn set_enabled_0x0045fa10_a_rising_edge_enables_the_requirements() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("needing", &["needed"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("needed", 0, 0, false), Owner::Game));
        effects.area[0].enabled = false;
        effects.first[0].enabled = false;
        effects.first[0].time = FIXTURE_TIME;
        effects.set_enabled((List::Area, 0), true);
        assert!(effects.first[0].enabled);
        assert_eq!(effects.first[0].time, 0.0);
    }

    /// A falling edge's UpdateDependencies(2) (0x0045FA34) switches off a requirement no other enabled effect needs
    /// (ReleaseRequirements 0x0045FAE0); one another enabled dependent holds stays on.
    #[test]
    fn set_enabled_0x0045fa10_a_falling_edge_releases_the_requirements() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("one", &["needed"]), Owner::Game));
        effects
            .area
            .push(Instance::new(requiring("two", &["needed"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("needed", 0, 0, false), Owner::Game));
        effects.set_enabled((List::Area, 0), false);
        assert!(effects.first[0].enabled, "the other dependent holds it");
        effects.set_enabled((List::Area, 1), false);
        assert!(!effects.first[0].enabled);
    }

    /// ReleaseRequirements 0x0045FAE0: a requirement no other dependent has enabled is switched off (0x0045FB9D).
    #[test]
    fn release_requirements_0x0045fae0_switches_off_an_unneeded_requirement() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("a", &["needed"]), Owner::Game));
        effects
            .area
            .push(Instance::new(requiring("b", &["needed"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("needed", 0, 0, false), Owner::Game));
        effects.area[0].enabled = false;
        effects.area[1].enabled = false;
        effects.release_requirements((List::Area, 0));
        assert!(!effects.first[0].enabled);
    }

    /// Another dependent enabled holds the requirement on (the OR at 0x0045FB89, the skip at 0x0045FB97), whichever list
    /// it sits in.
    #[test]
    fn release_requirements_0x0045fae0_keeps_a_requirement_another_enabled_dependent_needs() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("a", &["needed"]), Owner::Game));
        effects
            .last
            .push(Instance::new(requiring("b", &["needed"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("needed", 0, 0, false), Owner::Game));
        effects.area[0].enabled = false;
        effects.release_requirements((List::Area, 0));
        assert!(effects.first[0].enabled);
    }

    /// The releasing effect is skipped in its requirement's dependents (0x0045FB87): its own byte, still set, holds
    /// nothing on.
    #[test]
    fn release_requirements_0x0045fae0_does_not_count_the_releasing_effect() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("a", &["needed"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("needed", 0, 0, false), Owner::Game));
        assert!(effects.area[0].enabled);
        effects.release_requirements((List::Area, 0));
        assert!(!effects.first[0].enabled);
        assert!(effects.area[0].enabled, "its own byte is not touched");
    }

    /// Each requirement released is given UpdateDependencies(2) (0x0045FBA6) after SetEnabled(false), whether it was on
    /// or not: a chain is released to its base, through a link already off too.
    #[test]
    fn release_requirements_0x0045fae0_carries_down_a_chain_through_a_link_already_off() {
        for mid_on in [true, false] {
            let mut effects = Effects::default();
            effects.area.push(Instance::new(requiring("a", &["mid"]), Owner::Game));
            effects
                .first
                .push(Instance::new(requiring("mid", &["base"]), Owner::Game));
            effects
                .first
                .push(Instance::new(named("base", 0, 0, false), Owner::Game));
            effects.area[0].enabled = false;
            effects.first[0].enabled = mid_on;
            effects.release_requirements((List::Area, 0));
            assert!(!effects.first[0].enabled);
            assert!(!effects.first[1].enabled, "mid on: {mid_on}");
        }
    }

    /// Each requirement is weighed on its own (the loop over +0x74, 0x0045FBB2): one another dependent holds stays on,
    /// the other is released.
    #[test]
    fn release_requirements_0x0045fae0_weighs_each_requirement_alone() {
        let mut effects = Effects::default();
        effects
            .area
            .push(Instance::new(requiring("a", &["shared", "own"]), Owner::Game));
        effects
            .area
            .push(Instance::new(requiring("b", &["shared"]), Owner::Game));
        effects
            .first
            .push(Instance::new(named("shared", 0, 0, false), Owner::Game));
        effects
            .first
            .push(Instance::new(named("own", 0, 0, false), Owner::Game));
        effects.area[0].enabled = false;
        effects.release_requirements((List::Area, 0));
        assert!(effects.first[0].enabled);
        assert!(!effects.first[1].enabled);
    }

    /// `minlod` above the detail is skipped (0x004600B9), and with the frame effects off only an available effect runs
    /// (0x00456C70): da_colorfade alone in the game's files.
    #[test]
    fn what_runs() {
        let run = |p: Arc<Program>, on, detail, enabled| {
            let mut i = Instance::new(p, Owner::Game);
            i.enabled = enabled;
            Effects::runs(on, detail, &i)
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

    /// An area's floats ease over 2 s from the old list's (0x0067E392), moving only while the effect runs.
    #[test]
    fn an_area_eases_from_the_last() {
        let mut effects = Effects::default();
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

    /// SetValue 0x0045ED90 clears the ramp's running byte (+0x54, 0x0045ED97): the value set reads at once, from either
    /// caller's path, and a later frame's advance does not bring the stopped ramp back.
    #[test]
    fn set_value_0x0045ed90_stops_a_running_ramp() {
        let mut effects = Effects::default();
        let mut this = holding(3.0);
        this.blend_from(&holding(1.0), 2.0);
        this.set_value("Value", 7.0);
        assert!(this.floats[0].ramp.is_none());
        assert_eq!(this.get("Value"), 7.0);
        this.blend_from(&holding(1.0), 2.0);
        this.set_from_layout("value", 5.0);
        assert!(this.floats[0].ramp.is_none());
        assert_eq!(this.get("Value"), 5.0);
        effects.area = vec![this];
        effects.begin_frame(1.0, false);
        assert!(effects.area[0].floats[0].ramp.is_none());
        assert_eq!(effects.area[0].get("Value"), 5.0);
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
        let mut effects = Effects::default();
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

    /// FloatRamp::Begin 0x0045E0C0 runs a ramp only for a duration above 0 (0x0045E0E5): else the value is this one's at
    /// once and a running ramp stops. An unordered duration does not run either (the parity jump at 0x0045E0E5).
    #[test]
    fn a_blend_of_no_duration_sets_the_value_at_once() {
        for duration in [0.0, -1.0, f32::NAN] {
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

    /// FloatRamp::Begin 0x0045E0C0 zeroes the ramp's time (+0x14, 0x0045E0DB): a blend over a ramp partway along starts
    /// the new one at its beginning, from the other's value.
    #[test]
    fn a_blend_over_a_running_ramp_starts_it_over() {
        let mut this = holding(3.0);
        this.blend_from(&holding(1.0), 2.0);
        this.floats[0].ramp.as_mut().expect("ramp").elapsed = 1.5;
        this.blend_from(&holding(-1.0), 4.0);
        let ramp = this.floats[0].ramp.expect("ramp");
        assert_eq!((ramp.from, ramp.duration, ramp.elapsed), (-1.0, 4.0, 0.0));
        assert_eq!(this.get("Value"), -1.0);
    }

    /// FloatRamp::Begin 0x0045E0C0's current value (+0xC): the start for a ramp that runs (0x0045E0ED), the end for one
    /// that does not (0x0045E0FA).
    #[test]
    fn a_begun_ramp_reads_its_start_or_else_its_end() {
        let mut running = holding(3.0);
        running.blend_from(&holding(1.0), 0.5);
        assert_eq!(running.get("Value"), 1.0);
        let mut stopped = holding(3.0);
        stopped.blend_from(&holding(1.0), 0.0);
        assert_eq!(stopped.get("Value"), 3.0);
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

    /// The ramp ends once time / duration is 1 or more (0x0045F0DB); the float then reads its own value (GetValue
    /// 0x0045EDB0), through begin_frame.
    #[test]
    fn a_ramp_ends_at_a_ratio_of_one() {
        let mut r = ramp(0.0, 2.0, 1.0);
        assert!(!r.advance(1.0));
        let mut r = ramp(0.0, 2.0, 1.0);
        assert!(r.advance(0.5));
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
        effects.first.push(holding(6.0));
        effects.begin_frame(1.0, false);
        assert!(effects.first[0].floats[0].ramp.is_none());
        assert_eq!(effects.first[0].get("Value"), 6.0);
    }

    /// Only event 2 advances (0x0045F4B5): Start (event 0, from SetEnabled 0x0045FA10) leaves the ramp where it is.
    #[test]
    fn another_event_does_not_move_the_ramp() {
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
        effects.begin_frame(1.0, false);
        effects.begin_frame(0.25, false);
        assert_eq!(effects.frame_time, 0.25);
        effects.begin_frame(0.5, true);
        assert_eq!(effects.frame_time, 0.5);
    }

    /// Not paused, the application time adds each frame's seconds (FADD at 0x0052AE90).
    #[test]
    fn advance_application_time_0x0052ae80_sums_unpaused_steps() {
        let mut effects = Effects::default();
        for step in [1.0, 0.5, 0.25] {
            effects.begin_frame(step, false);
        }
        assert_eq!(effects.application_time, 1.75);
    }

    /// Paused, the step is dropped (FSTP ST0 at 0x0052AE99), and the sum resumes from the held value.
    #[test]
    fn advance_application_time_0x0052ae80_holds_while_paused_and_resumes() {
        let mut effects = Effects::default();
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
        let mut effects = Effects {
            application_time: 16_777_216.0,
            ..Default::default()
        };
        effects.begin_frame(1.0, false);
        assert_eq!(effects.application_time, 16_777_217.0);
    }

    /// ApplicationTime holds while paused, an effect's own time doesn't (0x0052AE80 against 0x0045EEE0).
    #[test]
    fn the_two_clocks() {
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        effects.begin_frame(0.5, false);
        effects.begin_frame(0.25, true);
        let mut out = Vec::new();
        let i = &effects.first[0];
        effects.value_of(i, &Source::Runtime(Runtime::FrameTime), &mut out);
        effects.value_of(i, &Source::Runtime(Runtime::ApplicationTime), &mut out);
        assert_eq!(out, vec![PlannedValue::Literal(0.25), PlannedValue::Literal(0.5)]);
    }

    /// Start (event 0, through Run 0x004600B0 from SetEnabled 0x0045FA10) puts `effect_time` to 0 (0x0045EFD2).
    #[test]
    fn start_puts_effect_time_to_zero() {
        let mut effects = Effects::default();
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
        let mut effects = Effects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        for _ in 0..1000 {
            effects.begin_frame(10.0, false);
        }
        assert_eq!(effects.first[0].time, 10000.0);
    }

    /// Only an effect that runs gets BeginFrame (Run 0x004600B0): a disabled one's time holds, and one whose minlod is above
    /// the detail.
    #[test]
    fn effect_time_holds_where_the_effect_does_not_run() {
        let mut effects = Effects::default();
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
        let effects = Effects::default();
        let i = Instance::new(named("x", 0, 0, false), Owner::Game);
        let mut out = Vec::new();
        effects.value_of(&i, &Source::Runtime(Runtime::BackBufferWidth), &mut out);
        effects.value_of(&i, &Source::Runtime(Runtime::BackBufferHeight), &mut out);
        assert_eq!(out, vec![PlannedValue::Width, PlannedValue::Height]);
    }

    /// A cut's CutsceneEnableLevelFBEs off (`Load` 0x007E214E) leaves the area's list undrawn and its clocks still (`Draw` 0x00456C14);
    /// the other two lists run on, and the teardown's 1 gives it back.
    #[test]
    fn the_area_list_has_its_own_switch() {
        /// Fixture: the layers of the two effects, and a `minlod` any detail passes.
        const AREA_LAYER: i32 = 20;
        const MANAGER_LAYER: i32 = 1;
        const ANY_DETAIL: i32 = 0;
        let mut effects = Effects::default();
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

    /// An effect `id` whose one step copies the back buffer into a target of its own name, so a plan's copies say which
    /// effects ran, in what order.
    fn copying(id: &str, available: bool) -> Instance {
        let program = copying_into(id, id, "4", "4");
        let program = Program {
            available,
            ..Arc::unwrap_or_clone(program)
        };
        Instance::new(Arc::new(program), Owner::Game)
    }

    fn ran(plan: &FramePlan) -> Vec<String> {
        copied_into(plan)
            .into_iter()
            .map(|s| match s {
                Surface::Target(name) => name.to_string(),
                _ => panic!("a copy into a target"),
            })
            .collect()
    }

    /// `Draw` 0x00456C10 tests its list's own byte (+0x10) first (0x00456C14) and, off, passes no event to any effect in
    /// it, an available one included: the area's list neither draws nor advances its clocks; the other lists go on.
    #[test]
    fn draw_0x00456c10_a_list_switched_off_runs_none_of_its_effects() {
        let mut effects = Effects::default();
        effects.first.push(copying("first", false));
        effects.area.push(copying("area", false));
        effects.area.push(copying("area_available", true));
        effects.last.push(copying("last", false));
        effects.set_area_enabled(false);
        effects.begin_frame(1.0, false);
        assert_eq!(ran(&effects.plan()), ["first", "last"]);
        assert_eq!((effects.area[0].time, effects.area[1].time), (0.0, 0.0));
        assert_eq!((effects.first[0].time, effects.last[0].time), (1.0, 1.0));
    }

    /// With the list's byte on and the frame effects on (0x00C1E8B5), every effect of the list is run (slot +4 at
    /// 0x00456C82), available or not: each draws and its `effect_time` advances.
    #[test]
    fn draw_0x00456c10_with_the_frame_effects_on_runs_every_effect() {
        let mut effects = Effects::default();
        effects.apply_changed_options(true, effects.detail());
        effects.area.push(copying("plain", false));
        effects.area.push(copying("available", true));
        effects.begin_frame(1.0, false);
        assert_eq!(ran(&effects.plan()), ["plain", "available"]);
        assert_eq!((effects.area[0].time, effects.area[1].time), (1.0, 1.0));
    }

    /// With the frame effects off, an effect is run only where its available byte (+0x88, compared at 0x00456C70) is set;
    /// one run still passes Run 0x004600B0's own test of its enabled byte.
    #[test]
    fn draw_0x00456c10_with_the_frame_effects_off_runs_only_an_available_effect() {
        let mut effects = Effects::default();
        effects.apply_changed_options(false, effects.detail());
        effects.area.push(copying("plain", false));
        effects.area.push(copying("available", true));
        effects.area.push(copying("available_disabled", true));
        effects.set_enabled((List::Area, 2), false);
        effects.begin_frame(1.0, false);
        assert_eq!(ran(&effects.plan()), ["available"]);
        assert_eq!(
            (effects.area[0].time, effects.area[1].time, effects.area[2].time),
            (0.0, 1.0, 0.0)
        );
    }

    /// `instance` with its program's minlod set to `min_lod`.
    fn at_min_lod(mut instance: Instance, min_lod: i32) -> Instance {
        instance.program = Arc::new(Program {
            min_lod,
            ..(*instance.program).clone()
        });
        instance
    }

    /// Run 0x004600B0 passes no event to an effect whose byte is clear (0x004600B3): at the frame's start its time and
    /// its ramp hold, and at EndFrame it draws nothing; the enabled one beside it does both.
    #[test]
    fn run_0x004600b0_a_disabled_effect_gets_no_event() {
        let mut effects = Effects::default();
        let mut off = holding(6.0);
        off.floats[0].ramp = Some(ramp(2.0, 4.0, 1.0));
        off.enabled = false;
        effects.first.push(off);
        effects.area.push(copying("on", false));
        let mut disabled = copying("off", false);
        disabled.enabled = false;
        effects.area.push(disabled);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.first[0].time, 0.0);
        assert_eq!(effects.first[0].floats[0].ramp.expect("ramp").elapsed, 1.0);
        assert_eq!((effects.area[0].time, effects.area[1].time), (1.0, 0.0));
        assert_eq!(ran(&effects.plan()), ["on"]);
    }

    /// A minlod above the detail setting (the signed JG at 0x004600C5) gets no event: no time, no drawing, and switching
    /// it on (the Start) leaves its time.
    #[test]
    fn run_0x004600b0_a_minlod_above_the_detail_gets_no_event() {
        let mut effects = Effects::default();
        let detail = effects.detail();
        effects.area.push(at_min_lod(copying("high", false), detail + 1));
        effects.begin_frame(1.0, false);
        assert_eq!(effects.area[0].time, 0.0);
        assert!(ran(&effects.plan()).is_empty());
        effects.area[0].time = FIXTURE_TIME;
        effects.set_enabled((List::Area, 0), false);
        effects.set_enabled((List::Area, 0), true);
        assert_eq!(effects.area[0].time, FIXTURE_TIME);
    }

    /// A minlod equal to the detail setting passes (JG not taken on equal, 0x004600C5): its time advances and it draws,
    /// and the Start zeroes its time.
    #[test]
    fn run_0x004600b0_a_minlod_equal_to_the_detail_runs() {
        let mut effects = Effects::default();
        let detail = effects.detail();
        effects.area.push(at_min_lod(copying("equal", false), detail));
        effects.begin_frame(1.0, false);
        assert_eq!(effects.area[0].time, 1.0);
        assert_eq!(ran(&effects.plan()), ["equal"]);
        effects.set_enabled((List::Area, 0), false);
        effects.set_enabled((List::Area, 0), true);
        assert_eq!(effects.area[0].time, 0.0);
    }

    /// An effect that runs has the event broadcast to its resources (0x004600CF), then its groups (0x00460105): the
    /// frame's start moves its effect_time and its ramp by the frame's seconds, and EndFrame draws its steps.
    #[test]
    fn run_0x004600b0_an_effect_that_runs_gets_the_event_at_its_resources_and_stages() {
        let mut effects = Effects::default();
        let mut i = holding(6.0);
        i.floats[0].ramp = Some(ramp(2.0, 4.0, 0.0));
        effects.first.push(i);
        effects.area.push(copying("drawn", false));
        effects.begin_frame(0.5, false);
        assert_eq!(effects.first[0].time, 0.5);
        assert_eq!(effects.first[0].floats[0].ramp.expect("ramp").elapsed, 0.5);
        assert_eq!(effects.area[0].time, 0.5);
        assert_eq!(ran(&effects.plan()), ["drawn"]);
    }

    /// The effects are run front to back (the index from 0 at 0x00456C5B up to the count at 0x00456C87), in the list's
    /// order and not by name; TriggerEvent 0x00456E70 draws the first, the area's, then the last list.
    #[test]
    fn draw_0x00456c10_runs_a_list_front_to_back() {
        let mut effects = Effects::default();
        for id in ["c", "a", "b"] {
            effects.area.push(copying(id, false));
        }
        effects.first.push(copying("z", false));
        effects.last.push(copying("0", false));
        assert_eq!(ran(&effects.plan()), ["z", "c", "a", "b", "0"]);
    }

    /// An empty list (no vector, or begin equal to end: 0x00456C1F, 0x00456C2D, 0x00456C5D) runs nothing.
    #[test]
    fn draw_0x00456c10_an_empty_list_runs_nothing() {
        let mut effects = Effects::default();
        effects.begin_frame(1.0, false);
        let plan = effects.plan();
        assert!(plan.steps.is_empty());
        assert!(plan.targets.is_empty());
    }

    /// `copying` with a layer.
    fn copying_at(id: &str, layer: i32) -> Instance {
        let program = Program {
            layer,
            ..Arc::unwrap_or_clone(copying_into(id, id, "4", "4"))
        };
        Instance::new(Arc::new(program), Owner::Game)
    }

    /// TriggerEvent 0x00456E70 passes the event to the first manager (0x00456EB0), the area's list (0x00456EC0), then the
    /// last manager (0x00456ECB), whatever the layers: a last list's low layer still draws after an area's high one.
    #[test]
    fn trigger_event_0x00456e70_runs_first_then_area_then_last() {
        let mut effects = Effects::default();
        effects.last.push(copying_at("last", 1));
        effects.area.push(copying_at("area", 20));
        effects.first.push(copying_at("first", 40));
        assert_eq!(ran(&effects.plan()), ["first", "area", "last"]);
    }

    /// With no area's list (0x00C1E8B0 null, skipped at 0x00456EBD) the two managers still get the event.
    #[test]
    fn trigger_event_0x00456e70_without_an_area_runs_the_two_managers() {
        let mut effects = Effects::default();
        effects.first.push(copying_at("first", 0));
        effects.last.push(copying_at("last", 0));
        effects.begin_frame(1.0, false);
        assert_eq!(ran(&effects.plan()), ["first", "last"]);
        assert_eq!((effects.first[0].time, effects.last[0].time), (1.0, 1.0));
    }

    /// The frame's start goes through the same three Draws: each list's running effects advance, and an area's list
    /// switched off (Draw's own test at 0x00456C14) is passed over while the managers' go on.
    #[test]
    fn trigger_event_0x00456e70_the_frames_start_reaches_every_list() {
        let mut effects = Effects::default();
        effects.first.push(copying_at("first", 0));
        effects.area.push(copying_at("area", 0));
        effects.last.push(copying_at("last", 0));
        effects.begin_frame(0.5, false);
        assert_eq!(
            (effects.first[0].time, effects.area[0].time, effects.last[0].time),
            (0.5, 0.5, 0.5)
        );
        effects.set_area_enabled(false);
        effects.begin_frame(0.5, false);
        assert_eq!(
            (effects.first[0].time, effects.area[0].time, effects.last[0].time),
            (1.0, 0.5, 1.0)
        );
    }

    fn last_ids(effects: &Effects) -> Vec<&str> {
        effects.last.iter().map(|i| i.program.id.as_str()).collect()
    }

    /// Add 0x00457400 appends (0x0045740F) then sorts (Sort 0x00457250 at 0x0045741D): an effect added after a higher layer
    /// draws before it.
    #[test]
    fn add_0x00457400_sorts_an_added_effect_into_layer_order() {
        let mut effects = Effects::default();
        effects.add_last(Instance::new(named("high", 30, 0, false), Owner::Game));
        effects.add_last(Instance::new(named("mid", 20, 0, false), Owner::Game));
        effects.add_last(Instance::new(named("low", 10, 0, false), Owner::Game));
        assert_eq!(last_ids(&effects), ["low", "mid", "high"]);
    }

    /// The whole list is sorted again on each add, with the game's sort (0x00456900): B then C added after A, all of one
    /// layer, leave C, A, B.
    #[test]
    fn add_0x00457400_resorts_the_whole_list_so_ties_follow_the_games_sort() {
        let mut effects = Effects::default();
        for id in ["a", "b", "c"] {
            effects.add_last(Instance::new(named(id, 5, 0, false), Owner::Game));
        }
        assert_eq!(last_ids(&effects), ["c", "a", "b"]);
    }

    /// push_back only grows the list: a second instance of an effect already there is added beside it.
    #[test]
    fn add_0x00457400_adds_beside_an_instance_already_there() {
        let mut effects = Effects::default();
        effects.add_last(Instance::new(named("da_dof", 5, 0, false), Owner::Dialogue));
        effects.add_last(Instance::new(named("da_dof", 5, 0, false), Owner::Cut(1, 2)));
        assert_eq!(effects.last.len(), 2);
        assert_eq!(last_ids(&effects), ["da_dof", "da_dof"]);
        assert_eq!(effects.last[0].owner, Owner::Cut(1, 2));
    }

    /// Add 0x00457400 with 1 at 0x0064CA03: the blur goes into the last list in layer order, as the book's own.
    #[test]
    fn create_effects_0x0064c630_adds_the_blur_to_the_last_list_sorted_by_layer() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, BLUR_EFFECT, 20, &[]);
        effects.add_last(Instance::new(named("high", 30, 0, false), Owner::Game));
        effects.add_last(Instance::new(named("low", 10, 0, false), Owner::Game));
        effects.create_effects();
        assert_eq!(last_ids(&effects), ["low", BLUR_EFFECT, "high"]);
        assert_eq!(effects.book_slot(), Some((List::Last, 1)));
    }

    /// `SetEnabled(false)` at 0x0064C9F4: the blur is added off.
    #[test]
    fn create_effects_0x0064c630_adds_the_blur_switched_off() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, BLUR_EFFECT, 0, &[]);
        effects.create_effects();
        assert_eq!(effects.last.len(), 1);
        assert!(!effects.last[0].enabled);
        assert_eq!(effects.last[0].owner, Owner::Book);
    }

    /// LoadFrameBufferEffects 0x004558F0 at 0x0064C8E0 processes the blur's requests: what it requires is in the first
    /// list, and the blur itself is not.
    #[test]
    fn create_effects_0x0064c630_loads_the_blurs_requirements_into_the_first_list() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, BLUR_EFFECT, 0, &["needed"]);
        put_requiring(&mut effects, "needed", 0, &[]);
        effects.create_effects();
        assert_eq!(first_ids(&effects), ["needed"]);
        assert_eq!(last_ids(&effects), [BLUR_EFFECT]);
    }

    /// A requirement already in the first list is not loaded again (ApplyFBEffectRequestToLoaded 0x00457590).
    #[test]
    fn create_effects_0x0064c630_does_not_load_a_requirement_already_there_again() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, BLUR_EFFECT, 0, &["needed"]);
        put_requiring(&mut effects, "needed", 0, &[]);
        effects.load_named_by_material("needed");
        effects.create_effects();
        assert_eq!(first_ids(&effects), ["needed"]);
    }

    /// No file gives the blur: +0 stays 0 and the add is skipped (0x0064C94B).
    #[test]
    fn create_effects_0x0064c630_adds_nothing_without_the_blurs_file() {
        let mut effects = Effects::default();
        effects.create_effects();
        assert!(effects.last.is_empty());
        assert!(effects.first.is_empty());
        assert_eq!(effects.book_slot(), None);
    }

    /// Add is called for the blur alone (0x0064CA03): da_colorfade, though its file is there, is in no list.
    #[test]
    fn create_effects_0x0064c630_puts_the_colour_fade_in_no_list() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, BLUR_EFFECT, 0, &[]);
        put_requiring(&mut effects, "da_colorfade", 0, &[]);
        effects.create_effects();
        let lists = [&effects.first, &effects.area, &effects.last];
        assert!(lists.iter().all(|l| l.iter().all(|i| i.program.id != "da_colorfade")));
        assert_eq!(last_ids(&effects), [BLUR_EFFECT]);
    }

    /// The blur made by CreateEffects is the one SetBlurState 0x0064C420 drives: off at the start, the state is off
    /// ([`BLUR_OFF`]), so mode 0 switches it on.
    #[test]
    fn create_effects_0x0064c630_leaves_a_blur_set_blur_state_fades_in() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, BLUR_EFFECT, 0, &[]);
        effects.create_effects();
        assert_eq!(effects.book_state, BLUR_OFF);
        effects.set_blur_state(0);
        assert!(effects.last[0].enabled);
    }

    /// An effect `id` of `layer` that requires `requires`, put in the library under its name as its file would give it.
    fn put_requiring<F: EffectFiles>(effects: &mut FrameEffects<F>, id: &str, layer: i32, requires: &[&str]) {
        let program = Program {
            requires: requires.iter().map(|r| (*r).to_owned()).collect(),
            ..Arc::unwrap_or_clone(named(id, layer, 0, false))
        };
        effects.library.insert(id.to_owned(), Some(Arc::new(program)));
    }

    fn first_ids(effects: &Effects) -> Vec<&str> {
        effects.first.iter().map(|i| i.program.id.as_str()).collect()
    }

    /// ProcessFBEffectRequests 0x004578D0 takes its queue from the last request to the first (0x00457989 down to
    /// 0x00457A48), each added and the list sorted: E requiring X then Y, all of one layer, adds Y, then X, then E,
    /// which the game's sort leaves E, Y, X (in file order it would be E, X, Y).
    #[test]
    fn process_fb_effect_requests_0x004578d0_takes_the_requests_last_first() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "e", 5, &["x", "y"]);
        put_requiring(&mut effects, "x", 5, &[]);
        put_requiring(&mut effects, "y", 5, &[]);
        effects.load_named_by_material("e");
        assert_eq!(first_ids(&effects), ["e", "y", "x"]);
    }

    /// LoadFrameBufferEffects 0x004558F0 processes the requests a file queued before MergeLoadedFBEffects 0x00457430
    /// adds its effect (0x004579FD): E requiring R requiring Q, all of one layer, adds Q, R, E, leaving E, Q, R.
    #[test]
    fn process_fb_effect_requests_0x004578d0_loads_a_requirements_own_first() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "e", 5, &["r"]);
        put_requiring(&mut effects, "r", 5, &["q"]);
        put_requiring(&mut effects, "q", 5, &[]);
        effects.load_named_by_material("e");
        assert_eq!(first_ids(&effects), ["e", "q", "r"]);
    }

    /// A request for an effect already loaded only links it (ApplyFBEffectRequestToLoaded 0x00457590; Merge's
    /// FindFrameBufferEffect reuses the one found): two effects requiring one leave one instance of it.
    #[test]
    fn process_fb_effect_requests_0x004578d0_adds_a_loaded_effect_once() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "a", 1, &["shared"]);
        put_requiring(&mut effects, "b", 2, &["shared"]);
        put_requiring(&mut effects, "shared", 0, &[]);
        effects.load_named_by_material("a");
        effects.load_named_by_material("b");
        assert_eq!(first_ids(&effects), ["shared", "a", "b"]);
    }

    /// The requesting effect is linked to the requested one (its requirements +0x70, 0x004575F0 and 0x00457506): the
    /// requiring effect's requirements are the instances in the first list.
    #[test]
    fn process_fb_effect_requests_0x004578d0_links_the_requester_to_what_it_requires() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "e", 9, &["x", "y"]);
        put_requiring(&mut effects, "x", 1, &[]);
        put_requiring(&mut effects, "y", 2, &[]);
        effects.load_named_by_material("e");
        assert_eq!(first_ids(&effects), ["x", "y", "e"]);
        let mut linked = effects.requirements((List::First, 2));
        linked.sort_by_key(|&(_, at)| at);
        assert_eq!(linked, [(List::First, 0), (List::First, 1)]);
    }

    /// A request whose file gives no effect merges nothing (the empty result skips the add and the sort, 0x00457463 and
    /// 0x0045756F) and the loop takes the next request (0x00457A48): E requiring X then a missing one, the missing one
    /// taken first, still adds X and then E.
    #[test]
    fn process_fb_effect_requests_0x004578d0_goes_on_past_a_file_that_gives_nothing() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "e", 5, &["x", "missing"]);
        put_requiring(&mut effects, "x", 5, &[]);
        effects.load_named_by_material("e");
        assert_eq!(first_ids(&effects), ["e", "x"]);
    }

    /// QueueFBEffectRequest 0x00457AA0 appends each request at the queue's back (0x00457B0C), and the queue is taken from
    /// the back: E's requirements A, B, C, all of one layer, are added C, B, A, then E, leaving E, B, C, A.
    #[test]
    fn queue_fb_effect_request_0x00457aa0_appends_so_the_last_written_loads_first() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "e", 5, &["a", "b", "c"]);
        for id in ["a", "b", "c"] {
            put_requiring(&mut effects, id, 5, &[]);
        }
        effects.load_named_by_material("e");
        assert_eq!(first_ids(&effects), ["e", "b", "c", "a"]);
    }

    /// A request only names its effect (0x00455C70); one no file gives adds nothing when processed, and the effect that
    /// queued it is still added with its other requirements.
    #[test]
    fn queue_fb_effect_request_0x00457aa0_a_request_no_file_gives_adds_nothing() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "e", 2, &["missing", "x"]);
        put_requiring(&mut effects, "x", 1, &[]);
        effects.load_named_by_material("e");
        assert_eq!(first_ids(&effects), ["x", "e"]);
    }

    /// The request carries its owner (+0x0, 0x00455C70): an area effect's requirement goes to the first list, and the
    /// area effect's requirements name it there.
    #[test]
    fn queue_fb_effect_request_0x00457aa0_links_the_owner_to_its_requirement() {
        let mut effects = Effects::default();
        put_requiring(&mut effects, "owner", 3, &["required"]);
        put_requiring(&mut effects, "required", 1, &[]);
        effects.set_area([("owner", &[][..])], None);
        assert_eq!(first_ids(&effects), ["required"]);
        assert_eq!(effects.requirements((List::Area, 0)), [(List::First, 0)]);
    }

    /// A host counting the files it is asked for, none of which gives an effect.
    #[derive(Default)]
    struct Counting {
        reads: usize,
    }

    impl EffectFiles for Counting {
        fn load_effect_file(&mut self, _name: &str, _shared_targets: &mut SharedTargets) -> Option<Arc<Program>> {
            self.reads += 1;
            None
        }
    }

    /// A file's name is recorded before it is loaded (0x004579E3), and a recorded one is not loaded again (0x00456280):
    /// a file that gave no effect is read once however often it is required, and adds nothing.
    #[test]
    fn process_fb_effect_requests_0x004578d0_reads_a_file_once() {
        let mut effects = FrameEffects::<Counting>::default();
        put_requiring(&mut effects, "a", 1, &["missing"]);
        put_requiring(&mut effects, "b", 2, &["missing"]);
        effects.load_named_by_material("a");
        effects.load_named_by_material("b");
        assert_eq!(effects.files.reads, 1);
        let ids: Vec<&str> = effects.first.iter().map(|i| i.program.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    /// A cut's action lives while given, each its own instance, enabled by its actor.
    #[test]
    fn a_cuts_effects() {
        let mut effects = Effects::default();
        effects
            .library
            .insert("da_dof".to_owned(), Some(named("da_dof", 5, 0, false)));
        let live = CutEffect {
            actor: 1,
            action: 2,
            effect: "da_dof".to_owned(),
            enabled: true,
            parameters: vec![CutParameter {
                name: "Value".to_owned(),
                value: 0.5,
                curve: None,
                element: None,
            }],
            ..CutEffect::default()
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

    /// An AFBE's effect: the floats Amount, Other and Time, and the vector Tint at 9s.
    fn cut_library() -> Effects {
        let mut effects = Effects::default();
        let program = Program {
            floats: ["Amount", "Other", "Time"]
                .map(|name| FloatResource {
                    name: name.to_owned(),
                    value: 1.0,
                })
                .to_vec(),
            vectors: vec![("Tint".to_owned(), [9.0; 4])],
            ..Arc::unwrap_or_clone(named("da_cut", 5, 0, true))
        };
        effects.library.insert("da_cut".to_owned(), Some(Arc::new(program)));
        effects
    }

    fn parameter(name: &str, value: f32, curve: Option<usize>, element: Option<usize>) -> CutParameter {
        CutParameter {
            name: name.to_owned(),
            value,
            curve,
            element,
        }
    }

    fn cut(parameters: Vec<CutParameter>, curves: Vec<f32>, time: f32) -> CutEffect {
        CutEffect {
            actor: 0,
            action: 0,
            effect: "da_cut".to_owned(),
            enabled: true,
            time,
            parameters,
            curves,
        }
    }

    fn tint(effects: &Effects) -> [f32; 4] {
        effects.last[0].vectors[0]
    }

    /// Add 0x00457400 at 0x007D4525: each action's own instance in the last list, added once.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_adds_each_actions_instance_once() {
        let mut e = cut_library();
        let a = cut(Vec::new(), Vec::new(), 0.0);
        let b = CutEffect { action: 1, ..a.clone() };
        e.set_cut_effects(&[a.clone(), b.clone()]);
        e.set_cut_effects(&[a, b]);
        assert_eq!(e.last.len(), 2);
        assert!(e.last.iter().any(|i| i.owner == Owner::Cut(0, 0)));
        assert!(e.last.iter().any(|i| i.owner == Owner::Cut(0, 1)));
    }

    /// The add sorts (the 1 pushed at 0x007D4522): the action's effect goes before one of a higher layer already there.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_adds_sorted_by_layer() {
        let mut e = cut_library();
        e.add_last(Instance::new(named("high", 30, 0, true), Owner::Game));
        e.set_cut_effects(&[cut(Vec::new(), Vec::new(), 0.0)]);
        assert_eq!(last_ids(&e), ["da_cut", "high"]);
    }

    /// An action with no effect (+0x28 null, 0x007D4516: its file gave none) does nothing, every update.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_does_nothing_without_an_effect() {
        let mut e = cut_library();
        let none = CutEffect {
            effect: "da_absent".to_owned(),
            ..cut(vec![parameter("Amount", 3.0, None, None)], Vec::new(), 1.0)
        };
        e.set_cut_effects(std::slice::from_ref(&none));
        e.set_cut_effects(&[none]);
        assert!(e.last.is_empty());
    }

    /// A cut effect's runtime Time is held (0x007DC038, tested first by OnEvent 0x0045EEE0): the frame's seconds do not
    /// add to it and an enabling edge does not zero it, while another effect of the same file counts on.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_its_runtime_time_holds_until_the_next_update() {
        let mut e = Effects::default();
        let program = named("da_cut", 5, 0, true);
        e.library.insert("da_cut".to_owned(), Some(program.clone()));
        e.add_last(Instance::new(program, Owner::Game));
        e.set_cut_effects(&[cut(Vec::new(), Vec::new(), 1.25)]);
        let at = e.last.iter().position(|i| i.owner == Owner::Cut(0, 0)).expect("cut");
        let other = 1 - at;
        e.begin_frame(0.5, false);
        assert_eq!(e.last[at].time, 1.25);
        assert_eq!(e.last[other].time, 0.5);
        e.set_enabled((List::Last, at), false);
        e.set_enabled((List::Last, at), true);
        assert_eq!(e.last[at].time, 1.25);
        e.set_cut_effects(&[cut(Vec::new(), Vec::new(), 2.0)]);
        assert_eq!(e.last[at].time, 2.0);
    }

    /// SetEnabled 0x0045FA10 every update with the actor's master-or-camera test (0x007D4536).
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_enables_by_its_actor() {
        let mut e = cut_library();
        let on = cut(Vec::new(), Vec::new(), 0.0);
        e.set_cut_effects(std::slice::from_ref(&on));
        assert!(e.last[0].enabled);
        e.set_cut_effects(&[CutEffect {
            enabled: false,
            ..on.clone()
        }]);
        assert!(!e.last[0].enabled);
        e.set_cut_effects(&[on]);
        assert!(e.last[0].enabled);
    }

    /// A float key: its curve at the frame where it has one, else its value; SetValue, so at once and a ramp stopped.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_sets_a_float_to_its_curve_or_value() {
        let mut e = cut_library();
        let params = vec![
            parameter("Amount", 3.0, Some(1), None),
            parameter("Other", 2.0, None, None),
        ];
        e.set_cut_effects(&[cut(params.clone(), vec![5.0, 7.0], 0.0)]);
        assert_eq!(e.last[0].get("Amount"), 7.0);
        assert_eq!(e.last[0].get("Other"), 2.0);
        let at = e.last[0].float_at("Other").expect("other");
        e.last[0].floats[at].ramp = Some(ramp(0.0, 2.0, 1.0));
        e.set_cut_effects(&[cut(params, vec![5.0, 40.0], 0.0)]);
        assert_eq!(e.last[0].get("Amount"), 40.0);
        assert!(e.last[0].floats[at].ramp.is_none());
        assert_eq!(e.last[0].floats[at].value, 2.0);
    }

    /// The float keys run in the file's order: the later of two with one name stands.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_applies_floats_in_file_order() {
        let mut e = cut_library();
        let params = vec![
            parameter("Amount", 1.5, None, None),
            parameter("Amount", 2.5, None, None),
        ];
        e.set_cut_effects(&[cut(params, Vec::new(), 0.0)]);
        assert_eq!(e.last[0].get("Amount"), 2.5);
    }

    /// The effect's resource decides (kind 3 at 0x007DBE11, kind 4 at 0x007DBE1A): a float with an element is still a
    /// float, a vector named takes its element, and a name the effect lacks sets nothing.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_sorts_by_the_effects_resource() {
        let mut e = cut_library();
        let params = vec![
            parameter("Amount", 3.0, None, Some(0)),
            parameter("Missing", 8.0, None, Some(0)),
            parameter("Tint", 1.0, None, Some(0)),
            parameter("Tint", 2.0, None, Some(1)),
            parameter("Tint", 3.0, None, Some(2)),
            parameter("Tint", 4.0, None, Some(3)),
        ];
        e.set_cut_effects(&[cut(params, Vec::new(), 0.0)]);
        assert_eq!(e.last[0].get("Amount"), 3.0);
        assert_eq!(e.last[0].get("Other"), 1.0);
        assert_eq!(tint(&e), [1.0, 2.0, 3.0, 4.0]);
    }

    /// The vector is written whole (0x007D4770): an element no parameter lists is 0, not the effect's own value.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_writes_the_vector_whole() {
        let mut e = cut_library();
        let params = vec![parameter("Tint", 4.0, None, Some(1))];
        e.set_cut_effects(&[cut(params, vec![6.0], 0.0)]);
        let v = tint(&e);
        assert_eq!(v[1], 4.0);
        assert_eq!(v[2], 0.0);
        assert_eq!(v[3], 0.0);
    }

    /// A slot's curve is put at the element the curve's number names (0x007D471D): element 3 holding curve 1 moves
    /// element 1, and element 3 keeps its value.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_puts_a_curve_at_its_numbers_element() {
        let mut e = cut_library();
        let params = vec![
            parameter("Tint", 1.0, None, Some(0)),
            parameter("Tint", 2.0, None, Some(1)),
            parameter("Tint", 3.0, None, Some(2)),
            parameter("Tint", 4.0, Some(1), Some(3)),
        ];
        e.set_cut_effects(&[cut(params, vec![10.0, 20.0], 0.0)]);
        assert_eq!(tint(&e), [1.0, 20.0, 3.0, 4.0]);
    }

    /// An unlisted slot's curve is 0 (the all-zero value, 0x007DBCC7): curve 0's value lands on element 0, over the
    /// value listed for it.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_an_unlisted_slot_evaluates_curve_0() {
        let mut e = cut_library();
        let params = vec![
            parameter("Tint", 1.0, None, Some(0)),
            parameter("Tint", 2.0, None, Some(1)),
        ];
        e.set_cut_effects(&[cut(params, vec![6.0], 0.0)]);
        assert_eq!(tint(&e), [6.0, 2.0, 0.0, 0.0]);
    }

    /// An element of 4 or more is not kept (0x007DBE4F): a vector with no other element is not written.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_drops_an_element_past_3() {
        let mut e = cut_library();
        let params = vec![parameter("Tint", 5.0, None, Some(4))];
        e.set_cut_effects(&[cut(params, vec![6.0], 0.0)]);
        assert_eq!(tint(&e), [9.0; 4]);
    }

    /// After the parameters the effect's Time is the action's own time (0x007D4782-0x007D47AA), a parameter naming it
    /// or not; an effect without a float Time has its runtime time set.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_sets_time_to_the_actions_time() {
        let mut e = cut_library();
        e.set_cut_effects(&[cut(Vec::new(), Vec::new(), 2.5)]);
        assert_eq!(e.last[0].get("Time"), 2.5);
        e.set_cut_effects(&[cut(vec![parameter("Time", 9.0, None, None)], Vec::new(), 3.0)]);
        assert_eq!(e.last[0].get("Time"), 3.0);
        let mut plain = Effects::default();
        plain
            .library
            .insert("da_cut".to_owned(), Some(named("da_cut", 5, 0, true)));
        plain.set_cut_effects(&[cut(Vec::new(), Vec::new(), 1.25)]);
        assert_eq!(plain.last[0].time, 1.25);
    }

    /// At tLocal = stop - start the action is no longer live and its effect leaves the list (0x007D47DB); a later live
    /// update adds it again.
    #[test]
    fn action_frame_buffer_effect_update_0x007d4500_leaves_the_list_at_its_stop() {
        use crate::conversation::cutscene::player::frame_effect_live;
        assert!(frame_effect_live(1.0, 3.0, 2.5));
        assert!(!frame_effect_live(1.0, 3.0, 3.0));
        let mut e = cut_library();
        let a = cut(Vec::new(), Vec::new(), 0.0);
        e.set_cut_effects(std::slice::from_ref(&a));
        e.set_cut_effects(&[]);
        assert!(e.last.is_empty());
        e.set_cut_effects(&[a]);
        assert_eq!(e.last.len(), 1);
    }

    /// `GameModeDialog::Leave` 0x006910D0 takes the dialogue's own da_dof (+0x2CC) out of the screen's effects
    /// (`VectorRemoveValue` at 0x00691158): once no line shows it, it is gone from the last list and a cut's own da_dof stays.
    #[test]
    fn game_mode_dialog_leave_0x006910d0_takes_the_dialogues_dof_out() {
        let mut effects = Effects::default();
        effects
            .library
            .insert("da_dof".to_owned(), Some(named("da_dof", 5, 0, false)));
        let cut = CutEffect {
            actor: 1,
            action: 2,
            effect: "da_dof".to_owned(),
            enabled: true,
            ..CutEffect::default()
        };
        effects.set_cut_effects(std::slice::from_ref(&cut));
        effects.set_dialogue(Some(&[("focus".to_owned(), 2.0)]));
        assert_eq!(effects.last.len(), 2);
        assert_eq!(effects.last.iter().filter(|i| i.owner == Owner::Dialogue).count(), 1);
        effects.set_dialogue(None);
        assert_eq!(effects.last.len(), 1);
        assert!(effects.last.iter().all(|i| i.owner != Owner::Dialogue));
    }

    /// A values table made by hand: its rows by index, each its cells by column. A column is found in any case, as the
    /// table's getter finds it by the lowered name's hash (0x0068FCC0 to 0x0068FCE1).
    fn dof_values(rows: &[&[(&str, f32)]]) -> impl Fn(usize, &str) -> Option<f32> {
        let rows: Vec<Vec<(String, f32)>> = rows
            .iter()
            .map(|r| r.iter().map(|&(c, v)| (c.to_owned(), v)).collect())
            .collect();
        move |row, column| {
            rows.get(row)?
                .iter()
                .find(|(c, _)| c.eq_ignore_ascii_case(column))
                .map(|&(_, v)| v)
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    /// A da_dof with two floats, NearFade 1 and FarFade 2, as its file gives them.
    fn dof_effects() -> Effects {
        let mut effects = Effects::default();
        let program = Arc::new(Program {
            floats: [("NearFade", 1.0), ("FarFade", 2.0)]
                .map(|(name, value)| FloatResource {
                    name: name.to_owned(),
                    value,
                })
                .to_vec(),
            ..Arc::unwrap_or_clone(named("da_dof", 5, 0, true))
        });
        effects.library.insert("da_dof".to_owned(), Some(program));
        effects
    }

    /// The dialogue's row is the first, by index, whose FocusDistance reads and is below 0 (0x0068FBD8: 0 and NaN are not,
    /// a row with no cell is passed over), and the search stops there (0x0068FBF7): a later negative row is not taken.
    #[test]
    fn init_depth_of_field_0x0068fa70_takes_the_first_row_below_zero() {
        let values = dof_values(&[
            &[(DOF_FOCUS_DISTANCE, 0.0), ("X", 1.0)],
            &[(DOF_FOCUS_DISTANCE, f32::NAN), ("X", 2.0)],
            &[("X", 3.0)],
            &[(DOF_FOCUS_DISTANCE, 5.0), ("X", 4.0)],
            &[(DOF_FOCUS_DISTANCE, -1.0), ("X", 5.0)],
            &[(DOF_FOCUS_DISTANCE, -2.0), ("X", 6.0)],
        ]);
        assert_eq!(init_depth_of_field(6, values, names(&["X"])), [("X".to_owned(), 5.0)]);
    }

    /// Only the first `value_rows` rows are searched (the row count, slot +0x14, at 0x0068FBEF).
    #[test]
    fn init_depth_of_field_0x0068fa70_searches_the_tables_rows_only() {
        let values = dof_values(&[&[(DOF_FOCUS_DISTANCE, 1.0)], &[(DOF_FOCUS_DISTANCE, -1.0), ("X", 2.0)]]);
        assert!(init_depth_of_field(1, values, names(&["X"])).is_empty());
        // An empty table has no row (JLE at 0x0068FBC2).
        let values = dof_values(&[&[(DOF_FOCUS_DISTANCE, -1.0), ("X", 2.0)]]);
        assert!(init_depth_of_field(0, values, names(&["X"])).is_empty());
    }

    /// Each parameter, in the parameters' table's order, takes the dialogue's row's cell in the column so named, in any
    /// case (0x0068FCC0 to 0x0068FCEE), and keeps the table's spelling for the float it sets (0x0068FD11).
    #[test]
    fn init_depth_of_field_0x0068fa70_sets_each_named_column_in_the_tables_order() {
        let values = dof_values(&[&[(DOF_FOCUS_DISTANCE, -1.0), ("NearFade", 7.0), ("FarFade", 9.0)]]);
        assert_eq!(
            init_depth_of_field(1, values, names(&["FarFade", "nearfade"])),
            [("FarFade".to_owned(), 9.0), ("nearfade".to_owned(), 7.0)]
        );
    }

    /// FindResource (0x004602D0 at 0x0068FD16) takes the name exactly: a parameter spelt in another case than da_dof's
    /// float, or naming no resource (JZ at 0x0068FD1D), sets nothing; the float spelt as the file spells it is set, unclamped
    /// (SetValue 0x0045ED90).
    #[test]
    fn init_depth_of_field_0x0068fa70_sets_the_float_spelt_exactly() {
        let values = dof_values(&[&[
            (DOF_FOCUS_DISTANCE, -1.0),
            ("NearFade", 7.0),
            ("FarFade", -30.0),
            ("Missing", 4.0),
        ]]);
        let parameters = init_depth_of_field(1, values, names(&["nearfade", "FarFade", "Missing"]));
        let mut effects = dof_effects();
        effects.set_dialogue(Some(parameters.as_slice()));
        let dof = effects
            .last
            .iter()
            .find(|i| i.owner == Owner::Dialogue)
            .expect("the dialogue's da_dof");
        assert_eq!(dof.get("NearFade"), 1.0, "another case: not set");
        assert_eq!(dof.get("FarFade"), -30.0);
        assert_eq!(dof.float_at("Missing"), None);
    }

    /// A parameter whose column has no cell in the dialogue's row sets nothing (JZ at 0x0068FD05) and the walk goes on.
    #[test]
    fn init_depth_of_field_0x0068fa70_passes_over_a_parameter_with_no_cell() {
        let values = dof_values(&[&[(DOF_FOCUS_DISTANCE, -1.0), ("A", 1.0), ("B", 2.0)]]);
        assert_eq!(
            init_depth_of_field(1, values, names(&["A", "Gone", "B"])),
            [("A".to_owned(), 1.0), ("B".to_owned(), 2.0)]
        );
    }

    /// With no row below 0 the row stays -1 (0x0068FB45) and nothing is set, but the dialogue's da_dof is still there and
    /// enabled (SetEnabled(true) at 0x0068FB32), with its file's values.
    #[test]
    fn init_depth_of_field_0x0068fa70_with_no_row_sets_nothing_but_keeps_the_effect() {
        let values = dof_values(&[&[(DOF_FOCUS_DISTANCE, 1.0), ("NearFade", 7.0)]]);
        let parameters = init_depth_of_field(1, values, names(&["NearFade"]));
        assert!(parameters.is_empty());
        let mut effects = dof_effects();
        effects.set_dialogue(Some(parameters.as_slice()));
        let dof = effects
            .last
            .iter()
            .find(|i| i.owner == Owner::Dialogue)
            .expect("the dialogue's da_dof");
        assert!(dof.enabled);
        assert_eq!(dof.get("NearFade"), 1.0);
        assert_eq!(dof.get("FarFade"), 2.0);
    }

    /// FocusDistance only marks the row: it is set only where the parameters' table names it.
    #[test]
    fn init_depth_of_field_0x0068fa70_sets_focus_distance_only_where_named() {
        let row: &[(&str, f32)] = &[(DOF_FOCUS_DISTANCE, -1.0), ("A", 1.0)];
        let rows = [row];
        let values = dof_values(&rows);
        assert_eq!(init_depth_of_field(1, values, names(&["A"])), [("A".to_owned(), 1.0)]);
        let values = dof_values(&rows);
        assert_eq!(
            init_depth_of_field(1, values, names(&[DOF_FOCUS_DISTANCE])),
            [(DOF_FOCUS_DISTANCE.to_owned(), -1.0)]
        );
    }

    /// The area's list for `FB_SETEFFECTRESOURCE` (0x00651880): two floats and a vector on "da_Tint", and a second effect
    /// whose float shares a name.
    fn script_area() -> Effects {
        let tint = Arc::new(Program {
            id: "da_Tint".to_owned(),
            layer: 0,
            min_lod: 0,
            available: false,
            floats: vec![
                FloatResource {
                    name: "Amount".to_owned(),
                    value: 1.0,
                },
                FloatResource {
                    name: "Other".to_owned(),
                    value: 2.0,
                },
            ],
            vectors: vec![("Colour".to_owned(), [1.0, 2.0, 3.0, 4.0])],
            requires: Vec::new(),
            targets: Vec::new(),
            steps: Vec::new(),
        });
        let mut effects = Effects::default();
        effects.area.push(Instance::new(tint, Owner::Game));
        effects
            .area
            .push(Instance::new(named("da_fade", 0, 0, false), Owner::Game));
        effects
    }

    /// `FrameBufferEffects::Find` (0x00456CA0 at 0x00651941) takes the effect's name in any case; an effect not found
    /// (JZ at 0x0065194C) changes nothing.
    #[test]
    fn fb_set_effect_resource_0x00651880_finds_the_effect_in_any_case() {
        let mut effects = script_area();
        effects.script_set_resource("DA_TINT", "Amount", 7.0);
        assert_eq!(effects.area[0].get("Amount"), 7.0);
        effects.script_set_resource("da_missing", "Amount", 9.0);
        effects.script_set_resource("da_missing", "Value", 9.0);
        assert_eq!(effects.area[0].get("Amount"), 7.0);
        assert_eq!(effects.area[1].get("Value"), 1.0);
    }

    /// `FindResource` (0x004602D0, a std::map find) takes the resource's name exactly: another case is no resource and
    /// nothing is set (0x00651958).
    #[test]
    fn fb_set_effect_resource_0x00651880_names_the_resource_exactly() {
        let mut effects = script_area();
        effects.script_set_resource("da_Tint", "amount", 7.0);
        effects.script_set_resource("da_Tint", "Missing", 7.0);
        assert_eq!(effects.area[0].get("Amount"), 1.0);
        assert_eq!(effects.area[0].get("Other"), 2.0);
    }

    /// Only a float (type 3, CMP at 0x0065195A) is written: a vector of the name, or the runtime `Time` the effect keeps
    /// apart from its floats, is left.
    #[test]
    fn fb_set_effect_resource_0x00651880_writes_only_a_float() {
        let mut effects = script_area();
        effects.area[0].time = 3.0;
        effects.script_set_resource("da_Tint", "Colour", 7.0);
        effects.script_set_resource("da_Tint", "Time", 7.0);
        assert_eq!(effects.area[0].vectors, [[1.0, 2.0, 3.0, 4.0]]);
        assert_eq!(effects.area[0].time, 3.0);
    }

    /// `FBFloat32Resource::SetValue` (0x0045ED90): the value as given, no clamp, any running ramp stopped (+0x54 cleared).
    #[test]
    fn fb_set_effect_resource_0x00651880_sets_the_value_as_given_and_stops_a_ramp() {
        let mut effects = script_area();
        effects.area[0].floats[0].ramp = Some(ramp(0.0, 2.0, 1.0));
        effects.script_set_resource("da_Tint", "Amount", -50.0);
        assert!(effects.area[0].floats[0].ramp.is_none());
        assert_eq!(effects.area[0].get("Amount"), -50.0);
        effects.script_set_resource("da_Tint", "Amount", 1.0e6);
        assert_eq!(effects.area[0].get("Amount"), 1.0e6);
    }

    /// Only the named resource of the first effect found is written: its other float, the other effect and the other lists
    /// are left.
    #[test]
    fn fb_set_effect_resource_0x00651880_touches_nothing_else() {
        let mut effects = script_area();
        effects
            .first
            .push(Instance::new(named("da_Tint", 0, 0, false), Owner::Game));
        effects
            .last
            .push(Instance::new(named("da_fade", 0, 0, false), Owner::Game));
        effects.script_set_resource("da_Tint", "Amount", 7.0);
        effects.script_set_resource("da_fade", "Value", 8.0);
        assert_eq!(effects.area[0].get("Amount"), 7.0);
        assert_eq!(effects.area[0].get("Other"), 2.0);
        assert_eq!(effects.area[1].get("Value"), 8.0);
        assert_eq!(effects.first[0].get("Value"), 1.0);
        assert_eq!(effects.last[0].get("Value"), 1.0);
    }

    /// Every effect of every list switched off, as a fixture: an instance is made enabled (`Instance::new`).
    fn all_off(effects: &mut Effects) {
        for i in effects
            .first
            .iter_mut()
            .chain(&mut effects.area)
            .chain(&mut effects.last)
        {
            i.enabled = false;
        }
    }

    /// `FB_SETEFFECTENABLED` (0x006519B0): `Find` (0x00456CA0 at 0x00651A3E) takes the area's effect by name in any case,
    /// and a name not found (JZ at 0x00651A45) switches nothing.
    #[test]
    fn fb_set_effect_enabled_0x006519b0_finds_the_effect_in_any_case() {
        let mut effects = script_area();
        all_off(&mut effects);
        effects.script_set_enabled("DA_TINT", true);
        assert!(effects.area[0].enabled);
        assert!(!effects.area[1].enabled);
        effects.script_set_enabled("da_missing", false);
        assert!(effects.area[0].enabled);
        assert!(!effects.area[1].enabled);
    }

    /// Only the area's list is searched (the object in 0x00C1E8B0, the area's `+0x5F4`): an effect of the name in the first
    /// or last list is left.
    #[test]
    fn fb_set_effect_enabled_0x006519b0_switches_only_the_areas_effect() {
        let mut effects = script_area();
        effects
            .first
            .push(Instance::new(named("da_Tint", 0, 0, true), Owner::Game));
        effects
            .last
            .push(Instance::new(named("da_Tint", 0, 0, true), Owner::Game));
        all_off(&mut effects);
        effects.script_set_enabled("da_tint", true);
        assert!(effects.area[0].enabled);
        assert!(!effects.first[0].enabled);
        assert!(!effects.last[0].enabled);
    }

    /// The flag goes through `SetEnabled` (0x0045FA10, CALL at 0x00651A52): switching on restarts `effect_time` on the
    /// rising edge only, a second on keeps it, and off clears the byte.
    #[test]
    fn fb_set_effect_enabled_0x006519b0_switches_through_set_enabled() {
        let mut effects = script_area();
        all_off(&mut effects);
        effects.area[0].time = FIXTURE_TIME;
        effects.script_set_enabled("da_Tint", true);
        assert!(effects.area[0].enabled);
        assert_eq!(effects.area[0].time, 0.0);
        effects.area[0].time = FIXTURE_TIME;
        effects.script_set_enabled("da_Tint", true);
        assert_eq!(effects.area[0].time, FIXTURE_TIME, "already on: no edge");
        effects.script_set_enabled("da_Tint", false);
        assert!(!effects.area[0].enabled);
        assert_eq!(effects.area[0].time, FIXTURE_TIME);
    }

    /// `SetEnabled`'s `UpdateDependencies`: switching an area effect on enables what it requires (0x0045FA50), and off
    /// releases it (0x0045FA34) once no other dependent holds it.
    #[test]
    fn fb_set_effect_enabled_0x006519b0_carries_the_requirements() {
        let mut effects = Effects::default();
        let needing = Arc::new(Program {
            id: "da_glow".to_owned(),
            layer: 0,
            min_lod: 0,
            available: true,
            floats: Vec::new(),
            vectors: Vec::new(),
            requires: vec!["da_blur".to_owned()],
            targets: Vec::new(),
            steps: Vec::new(),
        });
        effects.area.push(Instance::new(needing, Owner::Game));
        effects
            .first
            .push(Instance::new(named("da_blur", 0, 0, true), Owner::Game));
        all_off(&mut effects);
        effects.script_set_enabled("da_glow", true);
        assert!(effects.first[0].enabled);
        effects.script_set_enabled("da_glow", false);
        assert!(!effects.first[0].enabled);
    }
}
