use super::instruction::LineParser;
use super::xml::XmlAttribute;
use super::{Attribute, Effect, Event, Filter, Options, Requirement, Resource, ResourceKind, Stage, atoi, same};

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

/// The builder, `FBEffectBuilderXML2` (0x004698E0): a stack of states and the objects being built.
/// States: 0 the document, 1 in an Effect, 3 Resources, 4 a resource element, 5 implementation,
/// 6 stage, 7 filter, 10 an error (nothing more is read), 11 a skipped cinematics effect.
pub(super) struct Builder {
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
    pub(super) fn new(options: Options) -> Self {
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

    pub(super) fn in_filter(&self) -> bool {
        self.state() == 7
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

    pub(super) fn start(&mut self, name: &str, attributes: &[XmlAttribute<'_>]) {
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

    pub(super) fn end(&mut self, name: &str) {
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
    pub(super) fn text(&mut self, chunk: &str) {
        if !self.in_filter() {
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

    pub(super) fn done(self) -> Vec<Effect> {
        self.out
    }

    fn read_effect(&mut self, attributes: &[XmlAttribute<'_>]) {
        if attributes.is_empty() || !same(attributes[0].name, "id") {
            self.fail();
            return;
        }
        let mut effect = Effect {
            id: attributes[0].value().into_owned(),
            ..Effect::default()
        };
        let mut skip_cinematics = false;
        for attr in &attributes[1..] {
            if same(attr.name, "layer") {
                effect.layer = atoi(&attr.value());
            } else if same(attr.name, "domain") {
                if same(&attr.value(), "cinematics") && !self.options.cinematics_allowed {
                    effect.cinematics = true;
                    skip_cinematics = true;
                }
            } else if same(attr.name, "minlod") {
                effect.min_lod = atoi(&attr.value());
            } else if same(attr.name, "availability") {
                effect.available = atoi(&attr.value()) > 0;
            }
        }
        if skip_cinematics {
            self.push(11);
        }
        self.effect = Some(effect);
    }

    fn read_stage(&mut self, attributes: &[XmlAttribute<'_>]) {
        if attributes.len() < 2 || !same(attributes[0].name, "id") || !same(attributes[1].name, "event") {
            self.fail();
            return;
        }
        self.stage = Some(Stage {
            id: attributes[0].value().into_owned(),
            event: event_named(&attributes[1].value()),
            filters: Vec::new(),
        });
        self.stage_has_filter = false;
    }

    fn read_filter(&mut self, attributes: &[XmlAttribute<'_>]) {
        if attributes.is_empty() || !same(attributes[0].name, "id") {
            self.fail();
            return;
        }
        let mut material = String::new();
        for attr in &attributes[1..attributes.len().min(3)] {
            if same(attr.name, "material") {
                material = attr.value().into_owned();
                break;
            }
        }
        self.filter = Some(Filter {
            id: attributes[0].value().into_owned(),
            material,
            instructions: Vec::new(),
        });
    }

    fn read_resource(&mut self, name: &str, attributes: &[XmlAttribute<'_>]) {
        const KINDS: [(&str, ResourceKind); 5] = [
            ("target", ResourceKind::RenderTarget),
            ("backbuffer", ResourceKind::BackBuffer),
            ("float", ResourceKind::Float),
            ("vector4f", ResourceKind::Vector4f),
            ("runtime", ResourceKind::Runtime),
        ];
        if self.effect.is_none() || attributes.is_empty() || !same(attributes[0].name, "id") {
            self.fail();
            return;
        }
        if same(name, "requires") {
            if attributes.len() < 2 || !same(attributes[1].name, "effectid") {
                self.fail();
                return;
            }
            if let Some(effect) = self.effect.as_mut() {
                effect.requirements.push(Requirement {
                    id: attributes[0].value().into_owned(),
                    effect_id: attributes[1].value().into_owned(),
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
            id: attributes[0].value().into_owned(),
            attributes: Vec::with_capacity(attributes.len() - 1),
            index: 1,
        };
        for attr in &attributes[1..] {
            let value = attr.value().into_owned();
            if resource.kind == ResourceKind::BackBuffer && same(attr.name, "index") {
                resource.index = atoi(&value);
            }
            resource.attributes.push(Attribute {
                name: attr.name.to_owned(),
                value,
            });
        }
        self.resource = Some(resource);
    }
}
