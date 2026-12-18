//! A frame effect (`.ffx.xml`) out of the game's files, over its text: the effects a file holds, each with its id,
//! layer, minimum detail, availability, resources, the effects it requires and its stages by event, each stage's
//! filters holding the instructions their lines make.
//!
//! Sources: DAOLib's reading (`src/dao/core/FrameEffect.h`, `FrameEffect.cpp`, DAOLib #292), and the exe's builder it
//! mirrors (`FBEffectBuilderXML2`, 0x004698E0..0x0046A430, and `FBParseFilterLine`, 0x00461570). What is returned is
//! what the engine would hold: an effect the engine drops is not returned, a line it ignores makes no instruction, and
//! at the first error the engine stops the file while the effects before it stand.

mod builder;
mod instruction;
#[cfg(test)]
mod tests;
mod xml;

pub use self::xml::read;

/// A resource element's kind, by the engine's number for it. The engine has a texture kind (2) too, but no element
/// makes one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ResourceKind {
    /// `<target>`
    #[default]
    RenderTarget = 0,
    /// `<backbuffer>`
    BackBuffer = 1,
    /// `<float>`
    Float = 3,
    /// `<vector4f>`
    Vector4f = 4,
    /// `<runtime>`
    Runtime = 5,
}

/// A resource attribute's name and value in XML order.
pub type Attribute = (String, String);

/// An effect's resource. Its attributes after the id are kept as written, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub kind: ResourceKind,
    pub id: String,
    pub attributes: Vec<Attribute>,
    /// A back buffer's own index (its `index` attribute, else 1); unused by the others.
    pub index: i32,
}

impl Resource {
    /// The first attribute with this name, matched without case.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| same(key, name))
            .map(|(_, value)| value.as_str())
    }
}

impl Default for Resource {
    fn default() -> Self {
        Self {
            kind: ResourceKind::RenderTarget,
            id: String::new(),
            attributes: Vec::new(),
            index: 1,
        }
    }
}

/// `<requires id=".." effectid=".."/>`: the effect asks for another to be loaded and kept on with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requirement {
    pub id: String,
    pub effect_id: String,
}

/// When a stage runs, by the engine's number. A name the engine does not know is [`Event::Other`] (11): the stage is
/// read and never run. `Start` and `Stop` are the enable and disable events; a `Stop` stage never runs either, since
/// the effect is already off when the event is sent (0x0045FA10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Event {
    Start = 0,
    Stop = 1,
    BeginFrame = 2,
    EndFrame = 3,
    StaticGeomStart = 5,
    StaticGeomEnd = 6,
    MotionGeometryStart = 7,
    MotionGeometryEnd = 8,
    DistortionMaskEnd = 9,
    UserDefined = 10,
    #[default]
    Other = 11,
}

/// How a bind sets the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ViewportMode {
    #[default]
    Original = 0,
    Recalculate = 1,
    Stored = 2,
}

/// What a `bind` instruction binds to a render target slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BindSubject {
    /// A render target, or a back buffer resource (then `index` is its own).
    #[default]
    Resource,
    /// The word `backbuffer`.
    BackBuffer,
    /// The word `null`.
    Unbind,
}

/// One instruction parsed from a `<filter>` line.
#[derive(Clone, Debug, PartialEq)]
pub enum Instruction {
    /// `Name = 0.5`: sets a float resource of the effect to a literal.
    SetResource { resource: String, value: f32 },
    /// `param = Name`: the filter's shader parameter takes a resource's value (a float, a vector or a runtime value)
    /// each time the filter runs.
    ParameterFromResource {
        parameter: String,
        resource: String,
        kind: ResourceKind,
    },
    /// `Decal0 = Target`: the shader's texture is a render target or the back buffer.
    TextureFromResource { parameter: String, resource: String },
    /// `param = 0.5`: a shader parameter set to a literal.
    ParameterValue { parameter: String, value: f32 },
    /// `param = Target.width` or `.height`: a shader parameter set to a target's size as it was when the file was read.
    ParameterSize {
        parameter: String,
        target: String,
        /// True for `.height`, false for `.width`.
        height: bool,
    },
    /// `copy Source to Destination [filter point|linear]`.
    Copy {
        /// A render target's id, or `"backbuffer"`.
        source: String,
        /// A render target or back buffer resource.
        destination: String,
        /// 5 by default, 6 point, 7 linear.
        filter: i32,
        from_back_buffer: bool,
    },
    /// `bind ...`: what a render target slot is drawn to.
    Bind {
        subject: BindSubject,
        /// The render target's or back buffer resource's id.
        resource: String,
        /// The slot, `at N`.
        index: i32,
        viewport: ViewportMode,
    },
    /// `run semantic Name`, or `run` / `run preferred` for the material's default semantic.
    Run {
        /// Empty for the default semantic.
        semantic: String,
    },
    /// `dump Target [path]`: a debug aid that writes a target to a file.
    Dump {
        target: String,
        /// The target's id and `".dds"` where none is given.
        path: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub id: String,
    /// The material's name; empty where none.
    pub material: String,
    pub instructions: Vec<Instruction>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    pub id: String,
    pub event: Event,
    pub filters: Vec<Filter>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    pub id: String,
    /// The draw order, ascending.
    pub layer: i32,
    /// Not run below this detail setting.
    pub min_lod: i32,
    /// `domain="cinematics"` and read with the engine's flag off: it has no resources or stages.
    pub cinematics: bool,
    /// True if the `availability` attribute was a number above 0. The engine draws an effect only if this is set
    /// (while its global 0x00C1E8B5 is 0), so an effect with no attribute is not drawn.
    pub available: bool,
    pub resources: Vec<Resource>,
    pub requirements: Vec<Requirement>,
    pub stages: Vec<Stage>,
}

impl Effect {
    /// Returns the resource of an id (the engine's lookup is exact), or `None`.
    pub fn resource_named(&self, wanted: &str) -> Option<&Resource> {
        self.resources.iter().find(|r| r.id == wanted)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The engine's command-line option (0x00C1E8B7) that lets cinematics-only effects load whole. Off, as the engine
    /// runs unless asked.
    pub cinematics_allowed: bool,
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The event a name is (`ParseFBEffectEvent` 0x00455980), compared without case: [`Event::Other`] (11) for a name it
/// does not know. A frame effect's stage (`ReadElementAttributes` 0x00469E60) and a submission program's `trigger`
/// (`ParseTrigger` 0x00473360) both ask it. There is no 4.
pub fn event_named(name: &str) -> Event {
    const NAMES: [(&str, Event); 12] = [
        ("start", Event::Start),
        ("stop", Event::Stop),
        ("beginframe", Event::BeginFrame),
        ("endframe", Event::EndFrame),
        ("staticgeomstart", Event::StaticGeomStart),
        ("staticgeom_start", Event::StaticGeomStart),
        ("staticgeomend", Event::StaticGeomEnd),
        ("staticgeom_end", Event::StaticGeomEnd),
        ("motiongeometrystart", Event::MotionGeometryStart),
        ("motiongeometryend", Event::MotionGeometryEnd),
        ("distortionmaskend", Event::DistortionMaskEnd),
        ("userdefined", Event::UserDefined),
    ];
    NAMES
        .iter()
        .find(|(text, _)| same(name, text))
        .map_or(Event::Other, |(_, event)| *event)
}

/// `_wtoi`: leading blanks, a sign, digits; anything else is 0.
fn atoi(text: &str) -> i32 {
    let b = text.as_bytes();
    let mut at = 0;
    while at < b.len() && matches!(b[at], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        at += 1;
    }
    let mut negative = false;
    if at < b.len() && (b[at] == b'-' || b[at] == b'+') {
        negative = b[at] == b'-';
        at += 1;
    }
    let mut value: u32 = 0;
    while at < b.len() && b[at].is_ascii_digit() {
        value = value.wrapping_mul(10).wrapping_add(u32::from(b[at] - b'0'));
        at += 1;
    }
    if negative {
        (value as i32).wrapping_neg()
    } else {
        value as i32
    }
}
