//! A material definition (`.mat.xml`): its semantics, each a tree of logic blocks that picks a technique by shader
//! model and detail, the passes of each technique with their shaders and render state, and the parameters of each pass
//! with their defaults.
//!
//! Sources: DAOLib's reading (`src/dao/core/MaterialDefinition.h`, `MaterialDefinition.cpp`), and the GOG executable
//! (`MaterialBuilderXML2`, `0x0050D090` for element start and `0x0050C7E0` for element end; `MaterialLogicBlock`,
//! `0x00507280` to `0x00507437`; `MaterialSemantic`, `0x004F6AB0` to `0x004F6CD0`).

use crate::tags;

pub type Vector4 = [f32; 4];
pub type Matrix = [f32; 16];

const ZERO: Vector4 = [0.0; 4];
const IDENTITY: Matrix = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

/// What a parameter holds, as the engine makes it from `Type` and `Size`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A `Type` the engine makes nothing of; the reader leaves such a parameter out of a pass.
    Unknown,
    Texture,
    Float,
    Vector4,
    /// A `Vector4f` or `Vector4fArray` with a `Size` over 1.
    Vector4Array,
    Matrix,
}

/// A parameter of a pass or a parameter set, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    /// An `InternalParameter`, which the engine fills (a matrix, a shadow map).
    pub internal: bool,
    /// A copy of one a `ParameterSetRef` took from its set.
    pub from_set: bool,
    /// `"Texture"`, `"Float"`, `"Vector4f"`, `"Vector4fArray"`, `"Matrix4x4f"`, ...
    pub param_type: String,
    /// `"mml_vFalloffParams"`
    pub name: String,
    /// A texture's `SamplerName`; empty where none.
    pub sampler: String,
    /// `"0.65 10.0 1.5 1.5"`, `"Default_Missing"`
    pub default_value: Option<String>,
    /// An internal parameter's usage: `"ModelViewProjectionTrans"`.
    pub usage: String,
    /// A texture's sampler stage, where given.
    pub stage: String,
    /// An array's size, where given.
    pub size: String,
    /// A `Float`'s lowest value, `"-10000"` when not written.
    pub min: String,
    /// A `Float`'s highest value, `"10000"` when not written.
    pub max: String,
}

impl Default for Parameter {
    fn default() -> Self {
        Self {
            internal: false,
            from_set: false,
            param_type: String::new(),
            name: String::new(),
            sampler: String::new(),
            default_value: None,
            usage: String::new(),
            stage: String::new(),
            size: String::new(),
            min: "-10000".to_owned(),
            max: "10000".to_owned(),
        }
    }
}

impl Parameter {
    /// Returns what `Type` and `Size` make of it: `Vector4f` is an array when its `Size` is over 1.
    /// Meant for a plain parameter; an internal parameter's `Color4f` and `InternalDataReference` are [`Kind::Unknown`].
    pub fn kind_of(&self) -> Kind {
        if self.param_type.eq_ignore_ascii_case("Texture") {
            return Kind::Texture;
        }
        if self.param_type.eq_ignore_ascii_case("Float") {
            return Kind::Float;
        }
        if self.param_type.eq_ignore_ascii_case("Vector4f") || self.param_type.eq_ignore_ascii_case("Vector4fArray") {
            return if self.count() > 1 {
                Kind::Vector4Array
            } else {
                Kind::Vector4
            };
        }
        if self.param_type.eq_ignore_ascii_case("Matrix4x4f") {
            Kind::Matrix
        } else {
            Kind::Unknown
        }
    }

    /// Returns the sampler stage if one is written and is not `0xFFFF` (unassigned); the engine then finds a texture's
    /// stage by its `SamplerName` in the pixel shader.
    pub fn stage_number(&self) -> Option<i32> {
        if self.stage.is_empty() {
            return None;
        }
        let word = (leading_integer(&self.stage) & 0xFFFF) as i32;
        (word != 0xFFFF).then_some(word)
    }

    /// Returns `Size`, `1` where not written.
    pub fn count(&self) -> i32 {
        if self.size.is_empty() {
            1
        } else {
            leading_integer(&self.size) as i32
        }
    }

    /// Returns whether the engine takes the parameter as usable: it has a name, and a `Float` lies in `[Min, Max]`.
    /// A pass with one that is not is invalid.
    pub fn valid(&self) -> bool {
        if self.name.is_empty() {
            return false;
        }
        if self.kind_of() != Kind::Float {
            return true;
        }
        let value = self.float_value();
        leading_float(&self.min) <= value && value <= leading_float(&self.max)
    }

    /// Returns a `Float`'s `Default` as a number, `0.0` where it has none.
    pub fn float_value(&self) -> f32 {
        leading_float(self.default_value.as_deref().unwrap_or(""))
    }

    /// Returns the groups of four numbers of a `Default`, one more all zero for white space after the last number, and
    /// a group cut short with zeros after it.
    pub fn vector4_groups(&self) -> Vec<Vector4> {
        let mut groups = Vec::new();
        let text = self.default_value.as_deref().unwrap_or("");
        let mut at = 0;
        let mut ended = text.is_empty();
        while !ended {
            let mut group = ZERO;
            for component in &mut group {
                if !read_float(text, &mut at, component) || at >= text.len() {
                    ended = true;
                    break;
                }
            }
            groups.push(group);
        }
        groups
    }

    /// Returns a `Matrix4x4f`'s `Default`, 16 numbers in file order; `None` where it has none.
    pub fn matrix_default(&self) -> Option<Matrix> {
        let text = self.default_value.as_deref()?;
        if text.is_empty() {
            return None;
        }
        let mut matrix = [0.0; 16];
        let mut at = 0;
        for element in &mut matrix {
            if !read_float(text, &mut at, element) {
                break;
            }
        }
        Some(matrix)
    }

    /// Returns the value a `Vector4f` has with no override: the `Default`'s one group, else zeros.
    pub fn vector4_value(&self) -> Vector4 {
        let groups = self.vector4_groups();
        if groups.len() == 1 { groups[0] } else { ZERO }
    }

    /// Returns the value a `Vector4fArray` has with no override: `count()` groups of the `Default`, or `count()` zeros
    /// where it has fewer.
    pub fn vector4_array_value(&self) -> Vec<Vector4> {
        let mut groups = self.vector4_groups();
        let wanted = self.count().max(0) as usize;
        if groups.len() < wanted {
            return vec![ZERO; wanted];
        }
        groups.truncate(wanted);
        groups
    }

    /// Returns the value a `Matrix4x4f` has with no override: its `Default`, else the identity.
    pub fn matrix_value(&self) -> Matrix {
        self.matrix_default().unwrap_or(IDENTITY)
    }
}

/// A render pass of a technique.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    pub name: String,
    pub vertex_shader: String,
    pub pixel_shader: String,
    /// The render state's file, e.g. `"Skin.sta"`.
    pub state: String,
    /// The parameters the pass has: its own and the sets' it refers to, as they stand after the last is made. Plain
    /// parameters come first, then internal ones.
    pub parameters: Vec<Parameter>,
    /// The parameter sets it refers to, by name.
    pub sets: Vec<String>,
    /// The vertex data it requires: `"POSITION"`, `"TEXCOORD0"`.
    pub streams: Vec<String>,
    /// The frame effects whose parameters it takes: `"da_distortion"`.
    pub effects: Vec<String>,
    /// A pass with an `Effect` runs that frame-buffer effect's stages and has no shaders, state, parameters or streams.
    pub effect: String,
    /// The `Stage` ids it lists.
    pub stages: Vec<String>,
}

/// A rendering technique consisting of one or more passes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Technique {
    pub name: String,
    pub passes: Vec<Pass>,
}

/// When a logic block is taken: a shader model, and a detail where one is named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Test {
    pub shader_model: i32,
    /// `"HIGH"`, `"LOW"`, `"MEDIUM"`; empty for any.
    pub detail: String,
    /// The engine's flags word: `1` shader model 3, `2` shader model 2, `4` HIGH, `8` MEDIUM, `0x10` LOW.
    pub flags: u32,
}

/// A logic block: tests that hold for it and the blocks inside it, or the technique it draws with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub note: String,
    pub tests: Vec<Test>,
    /// The first technique; a block with one has no blocks inside it.
    pub technique: Option<Technique>,
    pub children: Vec<Self>,
}

/// A semantic of a material definition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Semantic {
    pub name: String,
    /// `"Character,Transparent"`; empty where none.
    pub render_class: String,
    /// The first `Logic` of the semantic, the root of its tree.
    pub logic: Option<Block>,
}

/// A reusable set of parameters referenced by passes via `ParameterSetRef`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParameterSet {
    pub name: String,
    pub parameters: Vec<Parameter>,
}

/// A material definition as its file says it, names as written, everything in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub sets: Vec<ParameterSet>,
    pub semantics: Vec<Semantic>,
}

impl Definition {
    /// Returns the semantic of a name, matched ignoring case, or `None`, as the engine finds it: of two with exactly
    /// the same name the first counts, and of two differing in case the later.
    pub fn semantic_named(&self, wanted: &str) -> Option<&Semantic> {
        for at in (0..self.semantics.len()).rev() {
            if !dropped(&self.semantics, at) && self.semantics[at].name.eq_ignore_ascii_case(wanted) {
                return Some(&self.semantics[at]);
            }
        }
        None
    }

    /// Returns the semantic the engine takes where none is named: the one named exactly `"Default"`, else the first.
    pub fn default_semantic(&self) -> Option<&Semantic> {
        let mut first = None;
        for at in 0..self.semantics.len() {
            if dropped(&self.semantics, at) {
                continue;
            }
            if self.semantics[at].name == "Default" {
                return Some(&self.semantics[at]);
            }
            if first.is_none() {
                first = Some(&self.semantics[at]);
            }
        }
        first
    }

    /// Returns the parameter set of a name, matched ignoring case, the first of that name; or `None`.
    pub fn set_named(&self, wanted: &str) -> Option<&ParameterSet> {
        self.sets.iter().find(|s| s.name.eq_ignore_ascii_case(wanted))
    }

    /// Returns a parameter of a pass by name (case-sensitive), or `None`; the pass's own and its sets' are in it.
    pub fn parameter_in<'a>(pass: &'a Pass, wanted: &str) -> Option<&'a Parameter> {
        pass.parameters.iter().find(|p| p.name == wanted)
    }
}

/// A semantic of a material as the engine builds it: the technique it draws with, and whether it is valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticState<'a> {
    pub semantic: &'a Semantic,
    pub technique: Option<&'a Technique>,
    pub valid: bool,
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r')
}

/// Reads a number from `at` as a wide stream's `>> float` does, white space skipped first, and moves `at` past it;
/// `false` (and `at` left unchanged) where no number starts there.
fn read_float(text: &str, at: &mut usize, out: &mut f32) -> bool {
    let b = text.as_bytes();
    let mut p = *at;
    while p < b.len() && is_space(b[p]) {
        p += 1;
    }
    let mut negative = false;
    if p < b.len() && (b[p] == b'+' || b[p] == b'-') {
        negative = b[p] == b'-';
        p += 1;
    }
    if p >= b.len() || (b[p] != b'.' && !b[p].is_ascii_digit()) {
        return false;
    }
    let Some((value, len)) = tags::from_chars(&text[p..]) else {
        return false;
    };
    *out = if negative { -value } else { value };
    *at = p + len;
    true
}

fn leading_float(text: &str) -> f32 {
    let mut at = 0;
    let mut value = 0.0;
    if read_float(text, &mut at, &mut value) {
        value
    } else {
        0.0
    }
}

/// The leading whole number of a string as `from_chars` / `wcstol` reads it, `0` where it has none.
fn leading_integer(text: &str) -> i64 {
    let b = text.as_bytes();
    let mut p = 0;
    while p < b.len() && is_space(b[p]) {
        p += 1;
    }
    let mut negative = false;
    if p < b.len() && (b[p] == b'+' || b[p] == b'-') {
        negative = b[p] == b'-';
        p += 1;
    }
    let start = p;
    while p < b.len() && b[p].is_ascii_digit() {
        p += 1;
    }
    if p == start {
        return 0;
    }
    let value: i64 = text[start..p].parse().unwrap_or(0);
    if negative { -value } else { value }
}

/// Calls `visit(name, value)` with each `name="value"` of a tag in order, matching `dao::core::xml::ForEachAttribute`.
fn for_each_attribute(tag: &str, mut visit: impl FnMut(&str, String)) {
    let b = tag.as_bytes();
    let Some(mut p) = b.iter().position(|&c| tags::space(c) || c == b'/') else {
        return;
    };
    while p < b.len() {
        while p < b.len() && (tags::space(b[p]) || b[p] == b'/') {
            p += 1;
        }
        let name_at = p;
        while p < b.len() && !tags::space(b[p]) && b[p] != b'=' {
            p += 1;
        }
        let name = &tag[name_at..p];
        while p < b.len() && tags::space(b[p]) {
            p += 1;
        }
        if name.is_empty() || p >= b.len() || b[p] != b'=' {
            return;
        }
        p += 1;
        while p < b.len() && tags::space(b[p]) {
            p += 1;
        }
        if p >= b.len() || (b[p] != b'"' && b[p] != b'\'') {
            return;
        }
        let quote = b[p] as char;
        let Some(end) = tag[p + 1..].find(quote).map(|n| p + 1 + n) else {
            return;
        };
        visit(name, tags::unescape(&tag[p + 1..end]));
        p = end + 1;
    }
}

/// The value of an attribute, matched ignoring case; the last of them where written twice.
fn attr(tag: &str, key: &str) -> Option<String> {
    let mut found = None;
    for_each_attribute(tag, |name, value| {
        if name.eq_ignore_ascii_case(key) {
            found = Some(value);
        }
    });
    found
}

fn named(tag: &str, key: &str) -> String {
    attr(tag, key).unwrap_or_default()
}

/// A name given as `key` or as `ID`, whichever is written last.
fn identified(tag: &str, key: &str) -> String {
    let mut found = String::new();
    for_each_attribute(tag, |name, value| {
        if name.eq_ignore_ascii_case(key) || name.eq_ignore_ascii_case("ID") {
            found = value;
        }
    });
    found
}

fn internal_type_known(param_type: &str) -> bool {
    const TYPES: [&str; 7] = [
        "Texture",
        "Matrix4x4f",
        "InternalDataReference",
        "Float",
        "Color4f",
        "Vector4f",
        "Vector4fArray",
    ];
    TYPES.iter().any(|known| param_type.eq_ignore_ascii_case(known))
}

fn parameter_of(tag: &str, internal: bool) -> Parameter {
    let mut parameter = Parameter {
        internal,
        from_set: false,
        param_type: named(tag, "Type"),
        name: identified(tag, "Name"),
        sampler: named(tag, "SamplerName"),
        default_value: attr(tag, "Default"),
        usage: named(tag, "Usage"),
        stage: named(tag, "Stage"),
        size: named(tag, "Size"),
        ..Parameter::default()
    };
    if let Some(min) = attr(tag, "Min") {
        parameter.min = min;
    }
    if let Some(max) = attr(tag, "Max") {
        parameter.max = max;
    }
    parameter
}

fn test_of(tag: &str) -> Test {
    let mut test = Test::default();
    for_each_attribute(tag, |name, value| {
        if name.eq_ignore_ascii_case("ShaderModel") {
            test.shader_model = leading_integer(&value) as i32;
            if test.shader_model == 3 {
                test.flags |= 1;
            } else if test.shader_model == 2 {
                test.flags |= 2;
                test.flags &= !0x1C;
            }
        } else if name.eq_ignore_ascii_case("Detail") {
            if test.flags & 2 == 0 {
                if value.eq_ignore_ascii_case("HIGH") {
                    test.flags |= 4;
                } else if value.eq_ignore_ascii_case("MEDIUM") {
                    test.flags |= 8;
                } else if value.eq_ignore_ascii_case("LOW") {
                    test.flags |= 0x10;
                }
            }
            test.detail = value;
        }
    });
    test
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Element {
    Material,
    Semantic,
    Logic,
    LogicTest,
    Technique,
    Pass,
    Parameter,
    InternalParameter,
    EffectParameter,
    RequiredStream,
    Stage,
    ParameterSet,
    ParameterSetRef,
    Unknown,
}

fn classify(name: &str) -> Element {
    const NAMES: [(&str, Element); 14] = [
        ("Material", Element::Material),
        ("Semantic", Element::Semantic),
        ("Logic", Element::Logic),
        ("LogicTest", Element::LogicTest),
        ("Technique", Element::Technique),
        ("Pass", Element::Pass),
        ("Parameter", Element::Parameter),
        ("ArtParameter", Element::Parameter),
        ("InternalParameter", Element::InternalParameter),
        ("EffectParameter", Element::EffectParameter),
        ("RequiredStreamData", Element::RequiredStream),
        ("Stage", Element::Stage),
        ("ParameterSet", Element::ParameterSet),
        ("ParameterSetRef", Element::ParameterSetRef),
    ];
    for (known, element) in NAMES {
        if name.eq_ignore_ascii_case(known) {
            return element;
        }
    }
    Element::Unknown
}

fn fits(child: Element, parent: Element) -> bool {
    match child {
        Element::Semantic | Element::ParameterSet => parent == Element::Material,
        Element::Logic => matches!(parent, Element::Semantic | Element::Logic),
        Element::LogicTest | Element::Technique => parent == Element::Logic,
        Element::Pass => parent == Element::Technique,
        Element::Parameter | Element::InternalParameter => matches!(parent, Element::Pass | Element::ParameterSet),
        Element::EffectParameter | Element::RequiredStream | Element::Stage | Element::ParameterSetRef => {
            parent == Element::Pass
        }
        Element::Material | Element::Unknown => false,
    }
}

enum OpenFrame {
    Material,
    Semantic(Semantic),
    ParameterSet(ParameterSet),
    Logic(Block),
    Technique(Technique),
    Pass(Pass),
    Leaf(Element),
}

impl OpenFrame {
    fn kind(&self) -> Element {
        match self {
            Self::Material => Element::Material,
            Self::Semantic(_) => Element::Semantic,
            Self::ParameterSet(_) => Element::ParameterSet,
            Self::Logic(_) => Element::Logic,
            Self::Technique(_) => Element::Technique,
            Self::Pass(_) => Element::Pass,
            Self::Leaf(e) => *e,
        }
    }
}

struct Held {
    parameter: Parameter,
    mapped: bool,
}

#[derive(Default)]
struct Reader {
    out: Definition,
    stack: Vec<OpenFrame>,
    plain: Vec<Held>,
    internal: Vec<Held>,
    seen: bool,
}

impl Reader {
    fn take(&mut self, mut tag: &str) {
        while let Some(&last) = tag.as_bytes().last()
            && tags::space(last)
        {
            tag = &tag[..tag.len() - 1];
        }
        let closing = tag.starts_with('/');
        let element = tags::element_of(if closing { &tag[1..] } else { tag });
        let closes = closing || tag.ends_with('/');
        if closing {
            self.close(element);
            return;
        }
        self.open(element, tag);
        if closes {
            self.close(element);
        }
    }

    fn open(&mut self, name: &str, tag: &str) {
        if name.eq_ignore_ascii_case("Meta") {
            return;
        }
        let kind = classify(name);
        if self.stack.is_empty() {
            if kind == Element::Material {
                self.out = Definition {
                    name: identified(tag, "Name"),
                    sets: Vec::new(),
                    semantics: Vec::new(),
                };
                self.seen = true;
                self.stack.push(OpenFrame::Material);
            }
            return;
        }
        if kind == Element::Material {
            return;
        }
        let parent_kind = self.stack.last().expect("non-empty").kind();
        if !fits(kind, parent_kind) {
            self.stack.push(OpenFrame::Leaf(Element::Unknown));
            return;
        }
        let frame = self.make(kind, tag);
        self.stack.push(frame);
    }

    fn make(&mut self, kind: Element, tag: &str) -> OpenFrame {
        match kind {
            Element::Semantic => OpenFrame::Semantic(Semantic {
                name: identified(tag, "Name"),
                render_class: named(tag, "RenderClass"),
                logic: None,
            }),
            Element::ParameterSet => OpenFrame::ParameterSet(ParameterSet {
                name: named(tag, "Name"),
                parameters: Vec::new(),
            }),
            Element::Logic => OpenFrame::Logic(Block {
                note: identified(tag, "Note"),
                tests: Vec::new(),
                technique: None,
                children: Vec::new(),
            }),
            Element::LogicTest => {
                if let Some(OpenFrame::Logic(block)) = self.stack.last_mut() {
                    block.tests.push(test_of(tag));
                }
                OpenFrame::Leaf(Element::LogicTest)
            }
            Element::Technique => OpenFrame::Technique(Technique {
                name: identified(tag, "Name"),
                passes: Vec::new(),
            }),
            Element::Pass => {
                self.plain.clear();
                self.internal.clear();
                OpenFrame::Pass(Pass {
                    name: identified(tag, "Name"),
                    vertex_shader: named(tag, "VertexShader"),
                    pixel_shader: named(tag, "PixelShader"),
                    state: named(tag, "State"),
                    parameters: Vec::new(),
                    sets: Vec::new(),
                    streams: Vec::new(),
                    effects: Vec::new(),
                    effect: named(tag, "Effect"),
                    stages: Vec::new(),
                })
            }
            _ => {
                self.fill(kind, tag);
                OpenFrame::Leaf(kind)
            }
        }
    }

    fn fill(&mut self, kind: Element, tag: &str) {
        match kind {
            Element::Parameter | Element::InternalParameter => {
                let parameter = parameter_of(tag, kind == Element::InternalParameter);
                if let Some(OpenFrame::ParameterSet(set)) = self.stack.last_mut() {
                    set.parameters.push(parameter);
                } else {
                    self.add_parameter(parameter, false);
                }
            }
            Element::EffectParameter => {
                if let Some(OpenFrame::Pass(pass)) = self.stack.last_mut() {
                    pass.effects.push(named(tag, "EffectName"));
                }
            }
            Element::RequiredStream => {
                if let Some(OpenFrame::Pass(pass)) = self.stack.last_mut() {
                    pass.streams.push(identified(tag, "Name"));
                }
            }
            Element::Stage => {
                if let Some(OpenFrame::Pass(pass)) = self.stack.last_mut() {
                    pass.stages.push(named(tag, "id"));
                }
            }
            Element::ParameterSetRef => {
                let set_ref = named(tag, "Ref");
                if let Some(OpenFrame::Pass(pass)) = self.stack.last_mut() {
                    pass.sets.push(set_ref.clone());
                }
                self.add_set(&set_ref);
            }
            _ => {}
        }
    }

    fn add_parameter(&mut self, parameter: Parameter, from_set: bool) {
        let known = if parameter.internal {
            internal_type_known(&parameter.param_type)
        } else {
            parameter.kind_of() != Kind::Unknown
        };
        if !known {
            return;
        }
        let list = if parameter.internal {
            &mut self.internal
        } else {
            &mut self.plain
        };
        let holder = list
            .iter()
            .position(|held| held.mapped && held.parameter.name == parameter.name);
        if from_set {
            list.push(Held {
                parameter,
                mapped: holder.is_none(),
            });
            return;
        }
        if let Some(idx) = holder {
            list.swap_remove(idx);
        }
        list.push(Held {
            parameter,
            mapped: false,
        });
    }

    fn add_set(&mut self, name: &str) {
        let Some(set_idx) = self.out.sets.iter().position(|s| s.name.eq_ignore_ascii_case(name)) else {
            return;
        };
        let params: Vec<Parameter> = self.out.sets[set_idx].parameters.clone();
        for internal in [true, false] {
            for parameter in &params {
                if parameter.internal == internal {
                    let mut copy = parameter.clone();
                    copy.from_set = true;
                    self.add_parameter(copy, true);
                }
            }
        }
    }

    fn finish_pass(&self, pass: &mut Pass) {
        if !pass.effect.is_empty() {
            pass.vertex_shader.clear();
            pass.pixel_shader.clear();
            pass.state.clear();
            pass.sets.clear();
            pass.streams.clear();
            pass.effects.clear();
            return;
        }
        for list in [&self.plain, &self.internal] {
            for held in list {
                pass.parameters.push(held.parameter.clone());
            }
        }
    }

    fn attach(&mut self, closed: OpenFrame, finish: bool) {
        match closed {
            OpenFrame::Pass(mut pass) => {
                if finish {
                    self.finish_pass(&mut pass);
                }
                if let Some(OpenFrame::Technique(technique)) = self.stack.last_mut() {
                    technique.passes.push(pass);
                }
            }
            OpenFrame::Technique(technique) => {
                if let Some(OpenFrame::Logic(block)) = self.stack.last_mut()
                    && block.technique.is_none()
                {
                    block.technique = Some(technique);
                }
            }
            OpenFrame::Logic(block) => match self.stack.last_mut() {
                Some(OpenFrame::Logic(parent)) => parent.children.push(block),
                Some(OpenFrame::Semantic(semantic)) if semantic.logic.is_none() => {
                    semantic.logic = Some(block);
                }
                _ => {}
            },
            OpenFrame::Semantic(semantic) => {
                self.out.semantics.push(semantic);
            }
            OpenFrame::ParameterSet(set) => {
                self.out.sets.push(set);
            }
            OpenFrame::Material | OpenFrame::Leaf(_) => {}
        }
    }

    fn close(&mut self, name: &str) {
        if name.eq_ignore_ascii_case("Meta") || self.stack.is_empty() {
            return;
        }
        let closed = self.stack.pop().expect("non-empty");
        self.attach(closed, true);
    }

    fn done(mut self) -> Option<Definition> {
        while let Some(open) = self.stack.pop() {
            self.attach(open, false);
        }
        self.seen.then_some(self.out)
    }
}

fn dropped(semantics: &[Semantic], at: usize) -> bool {
    let own = &semantics[at].name;
    semantics[..at].iter().any(|earlier| earlier.name == *own)
}

fn pass_valid(pass: &Pass) -> bool {
    if !pass.effect.is_empty() {
        return true;
    }
    if pass.vertex_shader.is_empty() || pass.pixel_shader.is_empty() {
        return false;
    }
    let plain: Vec<&Parameter> = pass.parameters.iter().filter(|p| !p.internal).collect();
    for i in 0..plain.len() {
        if !plain[i].valid() {
            return false;
        }
        for j in (i + 1)..plain.len() {
            let same_stage = plain[i].kind_of() == Kind::Texture
                && plain[j].kind_of() == Kind::Texture
                && plain[i].stage_number().is_some()
                && plain[i].stage_number() == plain[j].stage_number();
            if plain[i].name == plain[j].name || same_stage {
                return false;
            }
        }
    }
    true
}

fn technique_valid(technique: &Technique) -> bool {
    !technique.passes.is_empty() && technique.passes.iter().all(pass_valid)
}

fn block_valid(block: &Block) -> bool {
    if let Some(technique) = &block.technique
        && (!block.children.is_empty() || !technique_valid(technique))
    {
        return false;
    }
    block.children.iter().all(block_valid)
}

fn flags_of(block: &Block) -> u32 {
    block.tests.iter().fold(0u32, |acc, t| acc | t.flags)
}

fn tests_pass(flags: u32, level: i32, shader_model_3: bool) -> bool {
    let mut pass = true;
    if flags & 3 != 0 {
        if flags & 2 != 0 && level != 0 {
            pass = !shader_model_3;
        }
        if flags & 1 != 0 {
            if level == 0 {
                return false;
            }
            pass = pass && shader_model_3;
        }
        if !pass {
            return false;
        }
    }
    if flags & 0x1C != 0 {
        let mut admits = 0u32;
        if level >= 3 {
            admits |= flags & 4;
        }
        if level >= 2 {
            admits |= flags & 8;
        }
        if level >= 1 {
            admits |= flags & 0x10;
        }
        if !(1..=3).contains(&level) {
            admits = 0;
        }
        pass = admits != 0;
    }
    pass
}

fn select<'a>(
    block: &'a Block,
    level: i32,
    shader_model_3: bool,
    loads: &impl Fn(&Technique) -> bool,
) -> Option<&'a Technique> {
    if !tests_pass(flags_of(block), level, shader_model_3) {
        return None;
    }
    if let Some(technique) = &block.technique {
        return loads(technique).then_some(technique);
    }
    for child in &block.children {
        if let Some(chosen) = select(child, level, shader_model_3, loads) {
            return Some(chosen);
        }
    }
    None
}

fn technique_of<'a>(
    semantic: &'a Semantic,
    detail_level: i32,
    shader_model_3: bool,
    loads: &impl Fn(&Technique) -> bool,
) -> Option<&'a Technique> {
    let logic = semantic.logic.as_ref()?;
    if semantic.name.is_empty() || !block_valid(logic) {
        return None;
    }
    select(logic, detail_level, shader_model_3, loads)
}

/// Reads a material definition from its file's bytes; `None` where the text has no `Material` element.
pub fn read(bytes: &[u8]) -> Option<Definition> {
    read_str(&String::from_utf8_lossy(bytes))
}

/// Reads a material definition from its file's text; `None` where the text has no `Material` element.
pub fn read_str(text: &str) -> Option<Definition> {
    let mut reader = Reader::default();
    for tag in tags::tags(text) {
        reader.take(tag);
    }
    reader.done()
}

/// Returns the technique the engine draws a semantic with, or `None` where it draws nothing.
///
/// - `semantic`: the semantic's name; empty for the default.
/// - `detail_level`: graphics detail level (`0` lowest, `3` highest).
/// - `shader_model_3`: whether the device has shader model 3; otherwise taken as shader model 2.
/// - `loads`: answers whether a technique's passes load (pass `|_| true` to accept every technique).
pub fn select_technique<'a>(
    definition: &'a Definition,
    semantic: &str,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> Option<&'a Technique> {
    let chosen = if semantic.is_empty() {
        definition.default_semantic()
    } else {
        definition.semantic_named(semantic)
    }?;
    technique_of(chosen, detail_level, shader_model_3, &loads)
}

/// Returns every semantic of a material, in file order, with its technique and whether it is valid, as
/// [`select_technique`] judges each.
pub fn semantics<'a>(
    definition: &'a Definition,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> Vec<SemanticState<'a>> {
    definition
        .semantics
        .iter()
        .map(|semantic| {
            let technique = technique_of(semantic, detail_level, shader_model_3, &loads);
            SemanticState {
                semantic,
                technique,
                valid: technique.is_some(),
            }
        })
        .collect()
}

/// Returns whether the engine takes a material as valid: it has at least one valid semantic.
pub fn valid(
    definition: &Definition,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> bool {
    semantics(definition, detail_level, shader_model_3, loads)
        .iter()
        .any(|s| s.valid)
}

/// Returns the parameters a material object takes its defaults from, one of each kind and name, in the order the
/// engine visits them: the semantics, the passes of each one's technique, and the parameters of each pass, each last
/// to first, a name of a kind taken at its first visit.
pub fn defaults<'a>(
    definition: &'a Definition,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> Vec<&'a Parameter> {
    let mut taken: Vec<&'a Parameter> = Vec::new();
    for semantic in definition.semantics.iter().rev() {
        let Some(technique) = technique_of(semantic, detail_level, shader_model_3, &loads) else {
            continue;
        };
        for pass in technique.passes.iter().rev() {
            for p in pass.parameters.iter().rev() {
                let kind = p.kind_of();
                if kind != Kind::Unknown && !taken.iter().any(|t| t.kind_of() == kind && t.name == p.name) {
                    taken.push(p);
                }
            }
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Material Name="Character">
    <ParameterSet Name="Common">
        <Parameter Type="Float" Name="fRough" Default="0.5" Min="0" Max="1"/>
        <Parameter Type="Texture" Name="mml_tDiffuse" SamplerName="tDiff" Default="Default_Missing"/>
        <InternalParameter Type="Matrix4x4f" Name="mMVP" Usage="ModelViewProjectionTrans"/>
    </ParameterSet>
    <Semantic Name="Default" RenderClass="Character">
        <Logic Note="root">
            <Logic Note="SM3 High">
                <LogicTest ShaderModel="3" Detail="HIGH"/>
                <Technique Name="TechHigh">
                    <Pass Name="Main" VertexShader="Skin.vsh" PixelShader="Skin.psh" State="Skin.sta">
                        <ParameterSetRef Ref="common"/>
                        <Parameter Type="Float" Name="fRough" Default="0.25"/>
                        <Parameter Type="Vector4f" Name="vTint" Default="1 0.5 0.25 1"/>
                        <Parameter Type="UnknownType" Name="ignored"/>
                        <RequiredStreamData Name="POSITION"/>
                        <EffectParameter EffectName="da_distortion"/>
                    </Pass>
                </Technique>
            </Logic>
            <Logic Note="SM2">
                <LogicTest ShaderModel="2"/>
                <Technique Name="TechLow">
                    <Pass Name="Low" VertexShader="SkinLow.vsh" PixelShader="SkinLow.psh" State="Skin.sta"/>
                </Technique>
            </Logic>
        </Logic>
    </Semantic>
</Material>"#;

    #[test]
    fn reads_sets_semantics_logic_passes_and_parameter_overrides() {
        let def = read(SAMPLE.as_bytes()).unwrap();
        assert_eq!(def.name, "Character");
        assert_eq!(def.sets.len(), 1);
        assert!(def.set_named("COMMON").is_some());
        assert_eq!(def.semantics.len(), 1);
        assert_eq!(def.default_semantic().unwrap().name, "Default");

        let high = select_technique(&def, "", 3, true, |_| true).unwrap();
        assert_eq!(high.name, "TechHigh");
        let pass = &high.passes[0];
        assert_eq!(pass.vertex_shader, "Skin.vsh");
        assert_eq!(pass.streams, vec!["POSITION"]);
        assert_eq!(pass.effects, vec!["da_distortion"]);

        // Own parameter after ParameterSetRef replaces the set's copy via swap_remove + push;
        // plain parameters come before internal ones; unknown types are dropped.
        assert_eq!(pass.parameters.len(), 4);
        assert_eq!(pass.parameters[0].name, "mml_tDiffuse");
        assert!(pass.parameters[0].from_set);
        assert_eq!(pass.parameters[1].name, "fRough");
        assert!(!pass.parameters[1].from_set);
        assert_eq!(pass.parameters[1].float_value(), 0.25);
        assert_eq!(pass.parameters[2].name, "vTint");
        assert_eq!(pass.parameters[2].vector4_value(), [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(pass.parameters[3].name, "mMVP");
        assert!(pass.parameters[3].internal);

        // SM2 fallback when shader_model_3 is false, and also when detail_level is 0.
        let low = select_technique(&def, "default", 2, false, |_| true).unwrap();
        assert_eq!(low.name, "TechLow");
        let low_d0 = select_technique(&def, "", 0, true, |_| true).unwrap();
        assert_eq!(low_d0.name, "TechLow");

        assert!(valid(&def, 3, true, |_| true));
        let defs = defaults(&def, 3, true, |_| true);
        assert_eq!(defs.len(), 4);
    }

    #[test]
    fn parameter_value_parsing_matches_engine_edge_cases() {
        let v = Parameter {
            param_type: "Vector4f".to_owned(),
            name: "v".to_owned(),
            default_value: Some("1 2 3 4 ".to_owned()),
            ..Parameter::default()
        };
        assert_eq!(v.vector4_groups(), vec![[1.0, 2.0, 3.0, 4.0], [0.0; 4]]);
        // Two groups means Vector4Value returns zeros.
        assert_eq!(v.vector4_value(), [0.0; 4]);

        let arr = Parameter {
            param_type: "Vector4f".to_owned(),
            name: "a".to_owned(),
            size: "2".to_owned(),
            default_value: Some("1 2 3 4 5 6".to_owned()),
            ..Parameter::default()
        };
        assert_eq!(arr.kind_of(), Kind::Vector4Array);
        assert_eq!(
            arr.vector4_array_value(),
            vec![[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 0.0, 0.0]]
        );

        let m = Parameter {
            param_type: "Matrix4x4f".to_owned(),
            name: "m".to_owned(),
            ..Parameter::default()
        };
        assert_eq!(m.matrix_default(), None);
        assert_eq!(m.matrix_value(), IDENTITY);

        let tex = Parameter {
            param_type: "Texture".to_owned(),
            name: "t".to_owned(),
            stage: "65535".to_owned(),
            ..Parameter::default()
        };
        assert_eq!(tex.stage_number(), None);

        let out_of_range = Parameter {
            param_type: "Float".to_owned(),
            name: "f".to_owned(),
            default_value: Some("2.0".to_owned()),
            min: "0".to_owned(),
            max: "1".to_owned(),
            ..Parameter::default()
        };
        assert!(!out_of_range.valid());
    }

    #[test]
    fn effect_pass_clears_shader_fields_and_keeps_stages() {
        let xml = r#"<Material Name="Fx">
            <Semantic Name="Default">
                <Logic>
                    <Technique Name="T">
                        <Pass Name="P" Effect="bloom" VertexShader="v.vsh" PixelShader="p.psh" State="s.sta">
                            <Stage id="blur"/>
                            <RequiredStreamData Name="POSITION"/>
                        </Pass>
                    </Technique>
                </Logic>
            </Semantic>
        </Material>"#;
        let def = read_str(xml).unwrap();
        let tech = select_technique(&def, "", 3, true, |_| true).unwrap();
        let pass = &tech.passes[0];
        assert_eq!(pass.effect, "bloom");
        assert_eq!(pass.stages, vec!["blur"]);
        assert!(pass.vertex_shader.is_empty());
        assert!(pass.pixel_shader.is_empty());
        assert!(pass.state.is_empty());
        assert!(pass.streams.is_empty());
    }

    #[test]
    fn duplicate_semantics_and_case_lookup() {
        let xml = r#"<Material Name="M">
            <Semantic Name="Foo" RenderClass="First"/>
            <Semantic Name="Foo" RenderClass="DuplicateExact"/>
            <Semantic Name="foo" RenderClass="LaterDiffCase"/>
        </Material>"#;
        let def = read_str(xml).unwrap();
        // Exact duplicate is dropped; later differing in case wins.
        assert_eq!(def.semantic_named("FOO").unwrap().render_class, "LaterDiffCase");
        assert_eq!(def.default_semantic().unwrap().render_class, "First");
        assert_eq!(read_str("<Other/>"), None);
    }
}
