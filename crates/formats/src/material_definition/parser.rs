use crate::tags;

use super::parameter::{DEFAULT_MAX, DEFAULT_MIN, leading_integer};
use super::{Block, Definition, Kind, Parameter, ParameterSet, Pass, Semantic, Technique, Test};

/// Visits the raw attributes in the same order as `dao::core::xml::ForEachAttribute`.
fn for_each_attribute<'a>(tag: &'a str, mut visit: impl FnMut(&'a str, &'a str)) {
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
        visit(name, &tag[p + 1..end]);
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
    found.map(tags::unescape)
}

fn named(tag: &str, key: &str) -> String {
    attr(tag, key).unwrap_or_default()
}

/// A name given as `key` or as `ID`, whichever is written last.
fn identified(tag: &str, key: &str) -> String {
    let mut found = "";
    for_each_attribute(tag, |name, value| {
        if name.eq_ignore_ascii_case(key) || name.eq_ignore_ascii_case("ID") {
            found = value;
        }
    });
    tags::unescape(found)
}

fn parameter_known(parameter: &Parameter) -> bool {
    const TYPES: [&str; 7] = [
        "Texture",
        "Matrix4x4f",
        "InternalDataReference",
        "Float",
        "Color4f",
        "Vector4f",
        "Vector4fArray",
    ];
    if !parameter.internal {
        return parameter.kind_of() != Kind::Unknown;
    }
    TYPES
        .iter()
        .any(|known| parameter.param_type.eq_ignore_ascii_case(known))
}

fn parameter_of(tag: &str, internal: bool) -> Parameter {
    Parameter {
        internal,
        from_set: false,
        param_type: named(tag, "Type"),
        name: identified(tag, "Name"),
        sampler: named(tag, "SamplerName"),
        default_value: attr(tag, "Default"),
        usage: named(tag, "Usage"),
        stage: named(tag, "Stage"),
        size: named(tag, "Size"),
        min: attr(tag, "Min").unwrap_or_else(|| DEFAULT_MIN.to_owned()),
        max: attr(tag, "Max").unwrap_or_else(|| DEFAULT_MAX.to_owned()),
    }
}

fn test_of(tag: &str) -> Test {
    let mut test = Test::default();
    for_each_attribute(tag, |name, value| {
        if name.eq_ignore_ascii_case("ShaderModel") {
            test.shader_model = if value.contains('&') {
                leading_integer(&tags::unescape(value)) as i32
            } else {
                leading_integer(value) as i32
            };
            if test.shader_model == 3 {
                test.flags |= 1;
            } else if test.shader_model == 2 {
                test.flags |= 2;
                test.flags &= !0x1C;
            }
        } else if name.eq_ignore_ascii_case("Detail") {
            let value = tags::unescape(value);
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

fn add_parameter(list: &mut Vec<Held>, parameter: Parameter) {
    let holder = list
        .iter()
        .position(|held| held.mapped && held.parameter.name == parameter.name);
    if parameter.from_set {
        list.push(Held {
            parameter,
            mapped: holder.is_none(),
        });
    } else {
        if let Some(idx) = holder {
            list.swap_remove(idx);
        }
        list.push(Held {
            parameter,
            mapped: false,
        });
    }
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
                } else if parameter_known(&parameter) {
                    let list = if parameter.internal {
                        &mut self.internal
                    } else {
                        &mut self.plain
                    };
                    add_parameter(list, parameter);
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
                self.add_set(&set_ref);
                if let Some(OpenFrame::Pass(pass)) = self.stack.last_mut() {
                    pass.sets.push(set_ref);
                }
            }
            _ => {}
        }
    }

    fn add_set(&mut self, name: &str) {
        let Some(set) = self.out.set_named(name) else {
            return;
        };
        for parameter in &set.parameters {
            if parameter_known(parameter) {
                let list = if parameter.internal {
                    &mut self.internal
                } else {
                    &mut self.plain
                };
                let mut copy = parameter.clone();
                copy.from_set = true;
                add_parameter(list, copy);
            }
        }
    }

    fn finish_pass(&mut self, pass: &mut Pass) {
        if !pass.effect.is_empty() {
            pass.vertex_shader.clear();
            pass.pixel_shader.clear();
            pass.state.clear();
            pass.sets.clear();
            pass.streams.clear();
            pass.effects.clear();
            return;
        }
        pass.parameters.reserve(self.plain.len() + self.internal.len());
        pass.parameters.extend(self.plain.drain(..).map(|held| held.parameter));
        pass.parameters
            .extend(self.internal.drain(..).map(|held| held.parameter));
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
