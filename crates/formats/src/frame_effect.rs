//! A frame effect (`.ffx.xml`) out of the game's files, over its text: the effects a file holds, each with its id,
//! layer, minimum detail, availability, resources, the effects it requires and its stages by event, each stage's
//! filters holding the instructions their lines make.
//!
//! Sources: DAOLib's reading (`src/dao/core/FrameEffect.h`, `FrameEffect.cpp`, DAOLib #292), and the exe's builder it
//! mirrors (`FBEffectBuilderXML2`, 0x004698E0..0x0046A430, and `FBParseFilterLine`, 0x00461570). What is returned is
//! what the engine would hold: an effect the engine drops is not returned, a line it ignores makes no instruction, and
//! at the first error the engine stops the file while the effects before it stand.

use crate::tags;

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

/// A resource attribute as written in the XML, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub value: String,
}

/// An effect's resource. Its attributes after the id are kept as written, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub kind: ResourceKind,
    pub id: String,
    pub attributes: Vec<Attribute>,
    /// A back buffer's own index (its `index` attribute, else 1); unused by the others.
    pub index: i32,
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

/// Reads the effects of a `.ffx.xml`'s text, in file order.
///
/// An effect the engine would drop is not returned; at the first error the engine stops the file and the effects before
/// it stand. A `domain="cinematics"` effect read with [`Options::cinematics_allowed`] off is returned empty, and the
/// file's effects after it are lost.
pub fn read(text: &str, options: Options) -> Vec<Effect> {
    let mut builder = Builder::new(options);
    // Element names, which expat requires to match exactly.
    let mut open: Vec<String> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let Some(rel_lt) = text[at..].find('<') else {
            give_text(&mut builder, &text[at..]);
            break;
        };
        let lt = at + rel_lt;
        give_text(&mut builder, &text[at..lt]);
        let rest = &text[lt..];
        if let Some(next) = skip_markup(&mut builder, rest) {
            at = lt + next;
            continue;
        }
        let Some(close) = rest.find('>') else {
            break;
        };
        if !give_tag(&mut builder, &mut open, &rest[1..close]) {
            break;
        }
        at = lt + close + 1;
    }
    builder.done()
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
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

fn starts_with_digit(text: &str) -> bool {
    text.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

/// `_wtof` of a text that starts with a digit, matching DAOLib's `std::from_chars` into `double` cast to `float`.
fn number(text: &str) -> f32 {
    let b = text.as_bytes();
    let digits = |p: usize| b[p..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut p = digits(0);
    if b.get(p) == Some(&b'.') {
        p += 1 + digits(p + 1);
    }
    if matches!(b.get(p), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(p + 1), Some(b'+' | b'-')));
        let exp = digits(p + 1 + sign);
        if exp > 0 {
            p += 1 + sign + exp;
        }
    }
    let prefix = &text[..p];
    let Ok(value) = prefix.parse::<f64>() else {
        return 0.0;
    };
    let mantissa = prefix.split(['e', 'E']).next().unwrap_or_default();
    let not_zero = mantissa.bytes().any(|c| (b'1'..=b'9').contains(&c));
    if value.is_infinite() || (value == 0.0 && not_zero) {
        return 0.0;
    }
    value as f32
}

fn event_named(name: &str) -> Event {
    // The names of 0x00455980, without case. There is no 4.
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

fn is_target(resource: Option<&Resource>) -> bool {
    resource.is_some_and(|r| r.kind == ResourceKind::RenderTarget)
}

fn is_surface(resource: Option<&Resource>) -> bool {
    resource.is_some_and(|r| matches!(r.kind, ResourceKind::RenderTarget | ResourceKind::BackBuffer))
}

/// `wcstok(line, " \t")` and `wcstok(NULL, " \t")`.
struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn new(line: &'a str) -> Self {
        Self { rest: line }
    }

    fn next(&mut self) -> Option<&'a str> {
        let start = self.rest.find(|c| c != ' ' && c != '\t')?;
        self.rest = &self.rest[start..];
        let end = self.rest.find([' ', '\t']).unwrap_or(self.rest.len());
        let token = &self.rest[..end];
        self.rest = &self.rest[end..];
        Some(token)
    }
}

struct LineParser<'a> {
    effect: &'a Effect,
    filter: &'a mut Filter,
}

impl<'a> LineParser<'a> {
    fn new(effect: &'a Effect, filter: &'a mut Filter) -> Self {
        Self { effect, filter }
    }

    /// `FBParseFilterLine`, 0x00461570: the first word picks the parser, any other is an assignment.
    fn parse(&mut self, line: &str) -> bool {
        let mut tokens = Tokens::new(line);
        let Some(first) = tokens.next() else {
            return false;
        };
        if same(first, "copy") {
            return self.parse_copy(&mut tokens);
        }
        if same(first, "bind") {
            return self.parse_bind(&mut tokens);
        }
        if same(first, "run") {
            return self.parse_run(&mut tokens);
        }
        if same(first, "dump") {
            return self.parse_dump(&mut tokens);
        }
        self.parse_assignment(first, &mut tokens)
    }

    /// `FBParseAssignment`, 0x00460590. Every `"="` token is skipped, so `"a = b"`, `"a b"` and `"a = = b"` agree.
    fn parse_assignment(&mut self, lhs: &str, tokens: &mut Tokens<'_>) -> bool {
        let mut rhs;
        loop {
            rhs = tokens.next();
            if rhs != Some("=") {
                break;
            }
        }
        let Some(rhs) = rhs else {
            return false;
        };
        if self.effect.resource_named(lhs).is_some() {
            // Only a number sets it; anything else is ignored, and the line is accepted (0x00460653).
            if starts_with_digit(rhs) {
                self.filter.instructions.push(Instruction::SetResource {
                    resource: lhs.to_owned(),
                    value: number(rhs),
                });
            }
            return true;
        }
        if let Some(source) = self.effect.resource_named(rhs) {
            if is_surface(Some(source)) {
                self.filter.instructions.push(Instruction::TextureFromResource {
                    parameter: lhs.to_owned(),
                    resource: source.id.clone(),
                });
            } else {
                self.filter.instructions.push(Instruction::ParameterFromResource {
                    parameter: lhs.to_owned(),
                    resource: source.id.clone(),
                    kind: source.kind,
                });
            }
            return true;
        }
        // A number must start with a digit: "-3.5", ".5" and "+1" are not numbers (0x004607ED).
        if starts_with_digit(rhs) {
            self.filter.instructions.push(Instruction::ParameterValue {
                parameter: lhs.to_owned(),
                value: number(rhs),
            });
            return true;
        }
        // name.width or name.height of a target; a word with no "." fails at its lookup (0x0046085D).
        let Some((target_name, member)) = rhs.split_once('.') else {
            return false;
        };
        let target = self.effect.resource_named(target_name);
        if !is_surface(target) || !(same(member, "width") || same(member, "height")) {
            return false;
        }
        let Some(target) = target else {
            return false;
        };
        self.filter.instructions.push(Instruction::ParameterSize {
            parameter: lhs.to_owned(),
            target: target.id.clone(),
            height: same(member, "height"),
        });
        true
    }

    fn copy_filter(word: &str) -> i32 {
        if same(word, "point") {
            6
        } else if same(word, "linear") {
            7
        } else {
            5
        }
    }

    /// `FBParseCopy`, 0x00460A40: `copy Source [to] Destination [filter point|linear]`.
    fn parse_copy(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let source = tokens.next();
        let mut destination = tokens.next();
        if destination.is_some_and(|w| same(w, "to")) {
            destination = tokens.next();
        }
        let (Some(source), Some(destination)) = (source, destination) else {
            return false;
        };
        let mut mode = 5;
        while let Some(word) = tokens.next() {
            if !same(word, "filter") {
                break;
            }
            let Some(kind) = tokens.next() else {
                break;
            };
            mode = Self::copy_filter(kind);
        }
        let to = self.effect.resource_named(destination);
        let from_back_buffer = same(source, "backbuffer");
        let allowed = if from_back_buffer {
            is_surface(to)
        } else {
            is_target(self.effect.resource_named(source)) && is_target(to)
        };
        if !allowed {
            return false;
        }
        let Some(to) = to else {
            return false;
        };
        self.filter.instructions.push(Instruction::Copy {
            source: if from_back_buffer {
                "backbuffer".to_owned()
            } else {
                source.to_owned()
            },
            destination: to.id.clone(),
            filter: mode,
            from_back_buffer,
        });
        true
    }

    fn viewport_named(word: &str) -> ViewportMode {
        if same(word, "recalculate") {
            ViewportMode::Recalculate
        } else if same(word, "stored") {
            ViewportMode::Stored
        } else {
            ViewportMode::Original
        }
    }

    fn bind_first_word(
        &self,
        subject_kind: &mut BindSubject,
        resource_id: &mut String,
        index: &mut i32,
        word: &str,
        has_subject: &mut bool,
        state: &mut i32,
    ) -> bool {
        if let Some(resource) = self.effect.resource_named(word) {
            if !is_surface(Some(resource)) {
                return false;
            }
            *resource_id = resource.id.clone();
            *has_subject = true;
            *state = 1;
            if !is_target(Some(resource)) {
                *index = resource.index;
                *state = 3;
            }
        } else if same(word, "at") {
            *state = 2;
        } else if same(word, "viewport") {
            *state = 6;
        } else if same(word, "backbuffer") || same(word, "null") {
            *subject_kind = if same(word, "null") {
                BindSubject::Unbind
            } else {
                BindSubject::BackBuffer
            };
            *has_subject = true;
        }
        true
    }

    fn bind_later_word(index: &mut i32, viewport: &mut ViewportMode, word: &str, state: &mut i32) {
        match *state {
            1 => {
                if same(word, "at") {
                    *state = 2;
                } else if same(word, "viewport") {
                    *state = 6;
                }
            }
            2 => {
                *index = atoi(word);
                *state = 3;
            }
            3 | 5 | 6 => {
                if same(word, "viewport") {
                    *state = 7;
                }
            }
            _ => {
                // 7: the mode
                *viewport = Self::viewport_named(word);
                *state = 8;
            }
        }
    }

    /// `FBParseBind`, 0x00460CE0: a state machine over the words.
    fn parse_bind(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let mut subject = BindSubject::Resource;
        let mut resource = String::new();
        let mut index = 0;
        let mut viewport = ViewportMode::Original;
        let mut has_subject = false;
        let mut state = 0;
        while state != 8 {
            let Some(word) = tokens.next() else {
                break;
            };
            if state != 0 {
                Self::bind_later_word(&mut index, &mut viewport, word, &mut state);
            } else if !self.bind_first_word(
                &mut subject,
                &mut resource,
                &mut index,
                word,
                &mut has_subject,
                &mut state,
            ) {
                return false;
            }
        }
        if !has_subject {
            return false;
        }
        if subject == BindSubject::Unbind {
            viewport = ViewportMode::Original;
        }
        self.filter.instructions.push(Instruction::Bind {
            subject,
            resource,
            index,
            viewport,
        });
        true
    }

    /// 0x004610A0: `run [preferred | semantic Name]`.
    fn parse_run(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let mut semantic = String::new();
        if let Some(word) = tokens.next()
            && !same(word, "preferred")
        {
            let name = if same(word, "semantic") { tokens.next() } else { None };
            let Some(name) = name else {
                return false;
            };
            semantic = name.to_owned();
        }
        if self.filter.material.is_empty() {
            return false;
        }
        self.filter.instructions.push(Instruction::Run { semantic });
        true
    }

    /// `FBParseDump`, 0x00461190: `dump Target [path]`.
    fn parse_dump(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let resource = tokens.next().and_then(|target| self.effect.resource_named(target));
        if !is_target(resource) {
            return false;
        }
        let Some(resource) = resource else {
            return false;
        };
        let path = tokens
            .next()
            .map_or_else(|| format!("{}.dds", resource.id), str::to_owned);
        self.filter.instructions.push(Instruction::Dump {
            target: resource.id.clone(),
            path,
        });
        true
    }
}

/// The builder, `FBEffectBuilderXML2` (0x004698E0): a stack of states and the objects being built.
/// States: 0 the document, 1 in an Effect, 3 Resources, 4 a resource element, 5 implementation,
/// 6 stage, 7 filter, 10 an error (nothing more is read), 11 a skipped cinematics effect.
struct Builder {
    options: Options,
    states: Vec<i32>,
    out: Vec<Effect>,
    effect: Option<Effect>,
    stage: Option<Stage>,
    filter: Option<Filter>,
    resource: Option<Resource>,
    stage_has_filter: bool,
}

impl Builder {
    fn new(options: Options) -> Self {
        Self {
            options,
            states: vec![0],
            out: Vec::new(),
            effect: None,
            stage: None,
            filter: None,
            resource: None,
            stage_has_filter: false,
        }
    }

    fn state(&self) -> i32 {
        *self.states.last().unwrap_or(&0)
    }

    fn push(&mut self, state: i32) {
        self.states.push(state);
    }

    fn pop(&mut self) {
        if self.states.len() > 1 {
            self.states.pop();
        }
    }

    fn fail(&mut self) {
        self.push(10);
    }

    fn enter(&mut self, in_place: bool, state: i32) -> bool {
        if in_place {
            self.push(state);
        } else {
            self.fail();
        }
        in_place
    }

    fn start(&mut self, name: &str, attributes: &[Attribute]) {
        if self.state() >= 10 {
            return;
        }
        if same(name, "effect") {
            if self.state() == 0 && self.effect.is_none() {
                self.push(1);
                self.read_effect(attributes);
            } else {
                self.fail();
            }
        } else if same(name, "resources") {
            self.enter(self.state() == 1 && self.effect.is_some(), 3);
        } else if same(name, "implementation") {
            self.enter(self.state() == 1, 5);
        } else if same(name, "stage") {
            if self.enter(self.state() == 5 && self.stage.is_none(), 6) {
                self.read_stage(attributes);
            }
        } else if same(name, "filter") {
            if self.enter(self.state() == 6 && self.filter.is_none(), 7) {
                self.read_filter(attributes);
            }
        } else if self.state() == 3 && self.resource.is_none() && self.effect.is_some() {
            self.push(4);
            self.read_resource(name, attributes);
        }
    }

    fn end(&mut self, name: &str) {
        if self.state() == 10 {
            return;
        }
        if same(name, "effect") {
            let Some(effect) = self.effect.take() else {
                self.fail();
                return;
            };
            self.out.push(effect);
            self.pop(); // A skipped effect leaves its own state 1 on the stack, not 0 (0x00469D36).
            return;
        }
        if self.state() == 11 {
            return;
        }
        if same(name, "resources") || same(name, "implementation") {
            self.pop();
        } else if same(name, "stage") {
            if self.stage_has_filter
                && let (Some(stage), Some(effect)) = (self.stage.take(), self.effect.as_mut())
            {
                effect.stages.push(stage);
                self.pop();
            } else {
                self.fail();
            }
        } else if same(name, "filter") {
            if let (Some(filter), Some(stage)) = (self.filter.take(), self.stage.as_mut()) {
                stage.filters.push(filter);
                self.stage_has_filter = true;
                self.pop();
            } else {
                self.fail();
            }
        } else if self.state() == 4 {
            self.pop();
            if let (Some(resource), Some(effect)) = (self.resource.take(), self.effect.as_mut())
                && effect.resource_named(&resource.id).is_none()
            {
                effect.resources.push(resource);
            }
        }
    }

    /// One chunk of character data, which expat gives a line at a time (`OnCharacterData`, 0x00469BA0).
    fn text(&mut self, chunk: &str) {
        if self.state() != 7 {
            return;
        }
        let Some(start) = chunk.find(|c| !matches!(c, ' ' | '\t' | '\n')) else {
            return;
        };
        let mut line = &chunk[start..];
        let cut = line.char_indices().nth(255).map_or(line.len(), |(i, _)| i);
        line = &line[..cut];
        if let Some(hash) = line.find('#') {
            line = &line[..hash];
        }
        if line.is_empty() {
            return;
        }
        let ok = if let (Some(effect), Some(filter)) = (self.effect.as_ref(), self.filter.as_mut()) {
            LineParser::new(effect, filter).parse(line)
        } else {
            false
        };
        if !ok {
            self.fail();
        }
    }

    fn done(self) -> Vec<Effect> {
        self.out
    }

    fn read_effect(&mut self, attributes: &[Attribute]) {
        if attributes.is_empty() || !same(&attributes[0].name, "id") {
            self.fail();
            return;
        }
        let mut effect = Effect {
            id: attributes[0].value.clone(),
            ..Effect::default()
        };
        let mut skip_cinematics = false;
        for attr in &attributes[1..] {
            if same(&attr.name, "layer") {
                effect.layer = atoi(&attr.value);
            } else if same(&attr.name, "domain") {
                if same(&attr.value, "cinematics") && !self.options.cinematics_allowed {
                    effect.cinematics = true;
                    skip_cinematics = true;
                }
            } else if same(&attr.name, "minlod") {
                effect.min_lod = atoi(&attr.value);
            } else if same(&attr.name, "availability") {
                effect.available = atoi(&attr.value) > 0;
            }
        }
        if skip_cinematics {
            self.push(11);
        }
        self.effect = Some(effect);
    }

    fn read_stage(&mut self, attributes: &[Attribute]) {
        if attributes.len() < 2 || !same(&attributes[0].name, "id") || !same(&attributes[1].name, "event") {
            self.fail();
            return;
        }
        self.stage = Some(Stage {
            id: attributes[0].value.clone(),
            event: event_named(&attributes[1].value),
            filters: Vec::new(),
        });
        self.stage_has_filter = false;
    }

    fn read_filter(&mut self, attributes: &[Attribute]) {
        if attributes.is_empty() || !same(&attributes[0].name, "id") {
            self.fail();
            return;
        }
        let mut material = String::new();
        for attr in &attributes[1..attributes.len().min(3)] {
            if same(&attr.name, "material") {
                material = attr.value.clone();
                break;
            }
        }
        self.filter = Some(Filter {
            id: attributes[0].value.clone(),
            material,
            instructions: Vec::new(),
        });
    }

    fn read_resource(&mut self, name: &str, attributes: &[Attribute]) {
        const KINDS: [(&str, ResourceKind); 5] = [
            ("target", ResourceKind::RenderTarget),
            ("backbuffer", ResourceKind::BackBuffer),
            ("float", ResourceKind::Float),
            ("vector4f", ResourceKind::Vector4f),
            ("runtime", ResourceKind::Runtime),
        ];
        if self.effect.is_none() || attributes.is_empty() || !same(&attributes[0].name, "id") {
            self.fail();
            return;
        }
        if same(name, "requires") {
            if attributes.len() < 2 || !same(&attributes[1].name, "effectid") {
                self.fail();
                return;
            }
            if let Some(effect) = self.effect.as_mut() {
                effect.requirements.push(Requirement {
                    id: attributes[0].value.clone(),
                    effect_id: attributes[1].value.clone(),
                });
            }
            return;
        }
        let Some((_, kind)) = KINDS.iter().find(|(k, _)| same(name, k)) else {
            self.fail();
            return;
        };
        let mut resource = Resource {
            kind: *kind,
            id: attributes[0].value.clone(),
            attributes: Vec::new(),
            index: 1,
        };
        for attr in &attributes[1..] {
            resource.attributes.push(attr.clone());
            if resource.kind == ResourceKind::BackBuffer && same(&attr.name, "index") {
                resource.index = atoi(&attr.value);
            }
        }
        self.resource = Some(resource);
    }
}

fn trimmed_end(text: &str) -> &str {
    let b = text.as_bytes();
    let mut end = b.len();
    while end > 0 && tags::space(b[end - 1]) {
        end -= 1;
    }
    &text[..end]
}

fn parse_start(tag: &str) -> Option<(&str, Vec<Attribute>)> {
    let b = tag.as_bytes();
    let mut at = 0;
    while at < b.len() && !tags::space(b[at]) {
        at += 1;
    }
    let name = &tag[..at];
    if name.is_empty() {
        return None;
    }
    let mut attributes = Vec::new();
    loop {
        while at < b.len() && tags::space(b[at]) {
            at += 1;
        }
        if at >= b.len() {
            return Some((name, attributes));
        }
        let equals = at + tag[at..].find('=')?;
        let key = trimmed_end(&tag[at..equals]);
        at = equals + 1;
        while at < b.len() && tags::space(b[at]) {
            at += 1;
        }
        if key.is_empty() || at >= b.len() || (b[at] != b'"' && b[at] != b'\'') {
            return None;
        }
        let quote = b[at] as char;
        let end = at + 1 + tag[at + 1..].find(quote)?;
        attributes.push(Attribute {
            name: key.to_owned(),
            value: tags::unescape(&tag[at + 1..end]),
        });
        at = end + 1;
    }
}

fn normalized(text: &str) -> String {
    let raw = tags::unescape(text);
    let b = raw.as_bytes();
    let mut lines = String::with_capacity(raw.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\r' {
            lines.push('\n');
            if i + 1 < b.len() && b[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else {
            let ch = raw[i..].chars().next().unwrap_or('\0');
            lines.push(ch);
            i += ch.len_utf8();
        }
    }
    lines
}

fn give_text(builder: &mut Builder, text: &str) {
    let lines = normalized(text);
    let mut at = 0;
    while at < lines.len() {
        let end = lines[at..].find('\n').map_or(lines.len(), |rel| at + rel);
        builder.text(&lines[at..end]);
        at = end + 1;
    }
}

fn skip_markup(builder: &mut Builder, rest: &str) -> Option<usize> {
    let past = |opener: &str, closer: &str| {
        rest[opener.len()..]
            .find(closer)
            .map_or(rest.len(), |end| opener.len() + end + closer.len())
    };
    if rest.starts_with("<!--") {
        return Some(past("<!--", "-->"));
    }
    if rest.starts_with("<?") {
        return Some(past("<?", "?>"));
    }
    if rest.starts_with("<![CDATA[") {
        let Some(end) = rest.find("]]>") else {
            return Some(rest.len());
        };
        give_text(builder, &rest[9..end]);
        return Some(end + 3);
    }
    if rest.starts_with("<!") {
        return Some(past("<!", ">"));
    }
    None
}

fn give_tag(builder: &mut Builder, open: &mut Vec<String>, mut tag: &str) -> bool {
    if let Some(after_slash) = tag.strip_prefix('/') {
        let name = trimmed_end(after_slash);
        if open.last().map(String::as_str) != Some(name) {
            return false;
        }
        open.pop();
        builder.end(name);
        return true;
    }
    let self_closing = tag.ends_with('/');
    if self_closing {
        tag = &tag[..tag.len() - 1];
    }
    let Some((name, attributes)) = parse_start(tag) else {
        return false;
    };
    builder.start(name, &attributes);
    if self_closing {
        builder.end(name);
    } else {
        open.push(name.to_owned());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_complete_effect_with_resources_requirements_and_instructions() {
        let xml = r#"<?xml version="1.0"?>
<!-- comment -->
<FrameBufferEffects>
  <Effect id="Bloom" layer="10" minlod="2" availability="1">
    <Resources>
      <target id="Half" format="A16B16G16R16F" scale="0.5"/>
      <target id="Half" format="duplicate_dropped"/>
      <backbuffer id="BB" index="3"/>
      <float id="Threshold" value="0.8"/>
      <vector4f id="Tint"/>
      <runtime id="Time"/>
      <requires id="Req0" effectid="BaseEffect"/>
    </Resources>
    <Implementation>
      <Stage id="Main" event="EndFrame">
        <Filter id="Pass1" material="bloom_mat">
          # a comment line
          Threshold = 0.75
          Threshold = notanumber
          Decal0 = Half
          uThresh = Threshold
          uTint = Tint
          uTime = Time
          uGain = 2.5
          uW = Half.width
          uH = BB.HEIGHT
          copy backbuffer to Half filter linear
          copy Half Half filter point
          bind Half at 0 viewport recalculate
          bind BB viewport stored
          bind backbuffer
          bind null at 1 viewport stored
          run semantic BrightPass
          run preferred
          dump Half
          dump Half out.dds
        </Filter>
      </Stage>
    </Implementation>
  </Effect>
</FrameBufferEffects>"#;

        let effects = read(xml, Options::default());
        assert_eq!(effects.len(), 1);
        let e = &effects[0];
        assert_eq!(e.id, "Bloom");
        assert_eq!(e.layer, 10);
        assert_eq!(e.min_lod, 2);
        assert!(e.available);
        assert!(!e.cinematics);
        assert_eq!(e.resources.len(), 5);
        assert_eq!(e.resources[0].id, "Half");
        assert_eq!(e.resources[0].attributes.len(), 2);
        assert_eq!(e.resources[1].kind, ResourceKind::BackBuffer);
        assert_eq!(e.resources[1].index, 3);
        assert_eq!(e.requirements.len(), 1);
        assert_eq!(e.requirements[0].effect_id, "BaseEffect");

        assert_eq!(e.stages.len(), 1);
        let s = &e.stages[0];
        assert_eq!(s.event, Event::EndFrame);
        assert_eq!(s.filters.len(), 1);
        let f = &s.filters[0];
        assert_eq!(f.material, "bloom_mat");
        assert_eq!(
            f.instructions,
            vec![
                Instruction::SetResource {
                    resource: "Threshold".into(),
                    value: 0.75,
                },
                Instruction::TextureFromResource {
                    parameter: "Decal0".into(),
                    resource: "Half".into(),
                },
                Instruction::ParameterFromResource {
                    parameter: "uThresh".into(),
                    resource: "Threshold".into(),
                    kind: ResourceKind::Float,
                },
                Instruction::ParameterFromResource {
                    parameter: "uTint".into(),
                    resource: "Tint".into(),
                    kind: ResourceKind::Vector4f,
                },
                Instruction::ParameterFromResource {
                    parameter: "uTime".into(),
                    resource: "Time".into(),
                    kind: ResourceKind::Runtime,
                },
                Instruction::ParameterValue {
                    parameter: "uGain".into(),
                    value: 2.5,
                },
                Instruction::ParameterSize {
                    parameter: "uW".into(),
                    target: "Half".into(),
                    height: false,
                },
                Instruction::ParameterSize {
                    parameter: "uH".into(),
                    target: "BB".into(),
                    height: true,
                },
                Instruction::Copy {
                    source: "backbuffer".into(),
                    destination: "Half".into(),
                    filter: 7,
                    from_back_buffer: true,
                },
                Instruction::Copy {
                    source: "Half".into(),
                    destination: "Half".into(),
                    filter: 6,
                    from_back_buffer: false,
                },
                Instruction::Bind {
                    subject: BindSubject::Resource,
                    resource: "Half".into(),
                    index: 0,
                    viewport: ViewportMode::Recalculate,
                },
                Instruction::Bind {
                    subject: BindSubject::Resource,
                    resource: "BB".into(),
                    index: 3,
                    viewport: ViewportMode::Stored,
                },
                Instruction::Bind {
                    subject: BindSubject::BackBuffer,
                    resource: String::new(),
                    index: 0,
                    viewport: ViewportMode::Original,
                },
                Instruction::Bind {
                    subject: BindSubject::Unbind,
                    resource: String::new(),
                    index: 1,
                    viewport: ViewportMode::Original,
                },
                Instruction::Run {
                    semantic: "BrightPass".into(),
                },
                Instruction::Run {
                    semantic: String::new(),
                },
                Instruction::Dump {
                    target: "Half".into(),
                    path: "Half.dds".into(),
                },
                Instruction::Dump {
                    target: "Half".into(),
                    path: "out.dds".into(),
                },
            ]
        );
    }

    #[test]
    fn cinematics_effect_is_empty_and_drops_following_effects_when_disallowed() {
        let xml = r#"<Root>
            <Effect id="Cine" domain="cinematics" availability="1">
                <Resources><target id="T"/></Resources>
                <Implementation><Stage id="S" event="Start"><Filter id="F"/></Stage></Implementation>
            </Effect>
            <Effect id="After" availability="1"/>
        </Root>"#;

        let off = read(
            xml,
            Options {
                cinematics_allowed: false,
            },
        );
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].id, "Cine");
        assert!(off[0].cinematics);
        assert!(off[0].available);
        assert!(off[0].resources.is_empty());
        assert!(off[0].stages.is_empty());

        let on = read(
            xml,
            Options {
                cinematics_allowed: true,
            },
        );
        assert_eq!(on.len(), 2);
        assert!(!on[0].cinematics);
        assert_eq!(on[0].resources.len(), 1);
        assert_eq!(on[0].stages.len(), 1);
        assert_eq!(on[1].id, "After");
    }

    #[test]
    fn error_stops_file_while_earlier_effects_stand() {
        let xml = r#"<Root>
            <Effect id="Good"/>
            <Effect id="BadStage">
                <Implementation>
                    <Stage id="Empty" event="BeginFrame"/>
                </Implementation>
            </Effect>
            <Effect id="Never"/>
        </Root>"#;

        let effects = read(xml, Options::default());
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].id, "Good");
    }

    #[test]
    fn bind_viewport_after_subject_alone_stays_original() {
        let xml = r#"<Root>
            <Effect id="E">
                <Resources><target id="T"/></Resources>
                <Implementation>
                    <Stage id="S" event="staticgeom_start">
                        <Filter id="F">
                            bind T viewport recalculate
                        </Filter>
                    </Stage>
                </Implementation>
            </Effect>
        </Root>"#;

        let effects = read(xml, Options::default());
        assert_eq!(effects[0].stages[0].event, Event::StaticGeomStart);
        assert_eq!(
            effects[0].stages[0].filters[0].instructions,
            vec![Instruction::Bind {
                subject: BindSubject::Resource,
                resource: "T".into(),
                index: 0,
                viewport: ViewportMode::Original,
            }]
        );
    }
}
