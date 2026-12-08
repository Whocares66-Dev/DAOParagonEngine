//! A frame effect file (core's `dao/core/FrameEffect.h`, DAOLib #292, its `dev/FRAME_EFFECTS.md`): the effects a
//! `.ffx.xml` holds as the engine's builder (FBEffectBuilderXML2, 0x004698E0) holds them: resources, requirements,
//! stages by event, each filter's instructions. Copied out of the shim into Rust values, as the other wrappers are.

use crate::Result;
use paragon_formats::frame_effect as ffx;

/// A resource element's kind, by the engine's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    RenderTarget,
    BackBuffer,
    Float,
    Vector4f,
    Runtime,
}

impl From<ffx::ResourceKind> for ResourceKind {
    fn from(kind: ffx::ResourceKind) -> Self {
        match kind {
            ffx::ResourceKind::RenderTarget => Self::RenderTarget,
            ffx::ResourceKind::BackBuffer => Self::BackBuffer,
            ffx::ResourceKind::Float => Self::Float,
            ffx::ResourceKind::Vector4f => Self::Vector4f,
            ffx::ResourceKind::Runtime => Self::Runtime,
        }
    }
}

/// An effect's resource, its attributes after the id as written.
#[derive(Clone, Debug)]
pub struct Resource {
    pub kind: ResourceKind,
    pub id: String,
    pub attributes: Vec<(String, String)>,
    /// A back buffer's own index.
    pub index: i32,
}

impl Resource {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// When a stage runs, by the engine's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Start,
    Stop,
    BeginFrame,
    EndFrame,
    StaticGeomStart,
    StaticGeomEnd,
    MotionGeometryStart,
    MotionGeometryEnd,
    DistortionMaskEnd,
    UserDefined,
    Other,
}

impl From<ffx::Event> for Event {
    fn from(event: ffx::Event) -> Self {
        match event {
            ffx::Event::Start => Self::Start,
            ffx::Event::Stop => Self::Stop,
            ffx::Event::BeginFrame => Self::BeginFrame,
            ffx::Event::EndFrame => Self::EndFrame,
            ffx::Event::StaticGeomStart => Self::StaticGeomStart,
            ffx::Event::StaticGeomEnd => Self::StaticGeomEnd,
            ffx::Event::MotionGeometryStart => Self::MotionGeometryStart,
            ffx::Event::MotionGeometryEnd => Self::MotionGeometryEnd,
            ffx::Event::DistortionMaskEnd => Self::DistortionMaskEnd,
            ffx::Event::UserDefined => Self::UserDefined,
            ffx::Event::Other => Self::Other,
        }
    }
}

/// What a bind draws to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindSubject {
    /// A render target, or a back buffer resource.
    Resource(String),
    BackBuffer,
    Unbind,
}

/// A filter's line.
#[derive(Clone, Debug, PartialEq)]
pub enum Instruction {
    /// `Name = 0.5`: a float resource set to a literal.
    SetResource { resource: String, value: f32 },
    /// `param = Name`: the parameter takes a float, vector or runtime resource's value each time the filter runs.
    ParameterFromResource {
        parameter: String,
        resource: String,
        kind: ResourceKind,
    },
    /// `Decal0 = Target`: the shader's texture is a render target or a back buffer resource.
    TextureFromResource { parameter: String, resource: String },
    /// `param = 0.5`.
    ParameterValue { parameter: String, value: f32 },
    /// `param = Target.width` or `.height`.
    ParameterSize {
        parameter: String,
        target: String,
        height: bool,
    },
    /// `copy Source to Destination [filter ..]`.
    Copy {
        source: String,
        destination: String,
        filter: i32,
        from_back_buffer: bool,
    },
    /// `bind .. [at N] [viewport ..]`.
    Bind {
        subject: BindSubject,
        slot: i32,
        viewport: i32,
    },
    /// `run semantic Name`; empty for the material's default.
    Run { semantic: String },
    /// `dump Target [path]`: a debug aid.
    Dump { target: String, path: String },
}

#[derive(Clone, Debug)]
pub struct Filter {
    pub id: String,
    /// The material's name; empty where none.
    pub material: String,
    pub instructions: Vec<Instruction>,
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub id: String,
    pub event: Event,
    pub filters: Vec<Filter>,
}

/// An effect of a file. `available` is `availability` above 0: the engine draws it even with the frame effects switched
/// off (0x00456C10), and only da_colorfade has one.
#[derive(Clone, Debug)]
pub struct FrameEffectFile {
    pub id: String,
    pub layer: i32,
    pub min_lod: i32,
    pub cinematics: bool,
    pub available: bool,
    pub resources: Vec<Resource>,
    /// The effects it requires, by effect id.
    pub requires: Vec<String>,
    pub stages: Vec<Stage>,
}

impl FrameEffectFile {
    pub fn resource(&self, id: &str) -> Option<&Resource> {
        self.resources.iter().find(|r| r.id == id)
    }
}

/// The effects of a `.ffx.xml`'s text, in file order, what the engine would hold with its cinematics flag off
/// (0x00C1E8B7): a broken effect not there, nothing after a cinematics-only one.
pub fn read_frame_effects(text_of_file: &[u8]) -> Result<Vec<FrameEffectFile>> {
    let source = String::from_utf8_lossy(text_of_file);
    let effects = ffx::read(
        &source,
        ffx::Options {
            cinematics_allowed: false,
        },
    );
    Ok(effects.into_iter().map(effect_of).collect())
}

fn effect_of(e: ffx::Effect) -> FrameEffectFile {
    let resources = e
        .resources
        .into_iter()
        .map(|r| Resource {
            kind: r.kind.into(),
            id: r.id,
            attributes: r.attributes.into_iter().map(|a| (a.name, a.value)).collect(),
            index: r.index,
        })
        .collect();
    let requires = e.requirements.into_iter().map(|r| r.effect_id).collect();
    let stages = e
        .stages
        .into_iter()
        .map(|s| Stage {
            id: s.id,
            event: s.event.into(),
            filters: s.filters.into_iter().map(filter_of).collect(),
        })
        .collect();
    FrameEffectFile {
        id: e.id,
        layer: e.layer,
        min_lod: e.min_lod,
        cinematics: e.cinematics,
        available: e.available,
        resources,
        requires,
        stages,
    }
}

fn filter_of(f: ffx::Filter) -> Filter {
    Filter {
        id: f.id,
        material: f.material,
        instructions: f.instructions.into_iter().map(instruction_of).collect(),
    }
}

fn instruction_of(i: ffx::Instruction) -> Instruction {
    match i {
        ffx::Instruction::SetResource { resource, value } => Instruction::SetResource { resource, value },
        ffx::Instruction::ParameterFromResource {
            parameter,
            resource,
            kind,
        } => Instruction::ParameterFromResource {
            parameter,
            resource,
            kind: kind.into(),
        },
        ffx::Instruction::TextureFromResource { parameter, resource } => {
            Instruction::TextureFromResource { parameter, resource }
        }
        ffx::Instruction::ParameterValue { parameter, value } => Instruction::ParameterValue { parameter, value },
        ffx::Instruction::ParameterSize {
            parameter,
            target,
            height,
        } => Instruction::ParameterSize {
            parameter,
            target,
            height,
        },
        ffx::Instruction::Copy {
            source,
            destination,
            filter,
            from_back_buffer,
        } => Instruction::Copy {
            source,
            destination,
            filter,
            from_back_buffer,
        },
        ffx::Instruction::Bind {
            subject,
            resource,
            index,
            viewport,
        } => Instruction::Bind {
            subject: match subject {
                ffx::BindSubject::Resource => BindSubject::Resource(resource),
                ffx::BindSubject::BackBuffer => BindSubject::BackBuffer,
                ffx::BindSubject::Unbind => BindSubject::Unbind,
            },
            slot: index,
            viewport: viewport as i32,
        },
        ffx::Instruction::Run { semantic } => Instruction::Run { semantic },
        ffx::Instruction::Dump { target, path } => Instruction::Dump { target, path },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<Effect id="da_test" layer="7" minlod="1" availability="1">
        <resources>
            <requires id="c" effectid="da_copybackbuffer"/>
            <target id="Half" width="BACKBUFFER_WIDTH/2" height="BACKBUFFER_HEIGHT/2" format="A8R8G8B8" shared="true"/>
            <float id="Strength" value="0.5" range="0 1"/>
            <runtime id="Width" value="backbuffer_width"/>
        </resources>
        <implementation>
            <stage id="default" event="EndFrame">
                <filter id="One" material="GaussianBlur">
                    fAmount = Strength
                    fWidth = Width
                    fLiteral = 0.25
                    fSize = Half.height
                    Decal0 = Half
                    bind BACKBUFFER at 0
                    run semantic Blur
                </filter>
                <filter id="Finish">
                    copy BACKBUFFER to Half filter point
                </filter>
            </stage>
        </implementation>
    </Effect>"#;

    /// The file's order and values, and the engine's quirk that a number must start with a digit: `-0.25` is no number,
    /// so its line fails, and the effect is gone (0x00460653).
    #[test]
    fn a_file_read_through_the_shim() {
        let effects = read_frame_effects(FILE.as_bytes()).expect("read");
        assert_eq!(effects.len(), 1);
        let e = &effects[0];
        assert_eq!(
            (e.id.as_str(), e.layer, e.min_lod, e.available),
            ("da_test", 7, 1, true)
        );
        assert_eq!(e.requires, ["da_copybackbuffer"]);
        assert_eq!(e.resources.len(), 3);
        let half = e.resource("Half").expect("the target");
        assert_eq!(half.kind, ResourceKind::RenderTarget);
        assert_eq!(half.attribute("width"), Some("BACKBUFFER_WIDTH/2"));
        assert_eq!(e.resource("Strength").map(|r| r.kind), Some(ResourceKind::Float));
        assert_eq!(e.resource("Width").map(|r| r.kind), Some(ResourceKind::Runtime));
        let stage = &e.stages[0];
        assert_eq!(stage.event, Event::EndFrame);
        assert_eq!(stage.filters[0].material, "GaussianBlur");
        let lines = &stage.filters[0].instructions;
        assert!(lines.contains(&Instruction::ParameterFromResource {
            parameter: "fAmount".into(),
            resource: "Strength".into(),
            kind: ResourceKind::Float,
        }));
        assert!(lines.contains(&Instruction::ParameterValue {
            parameter: "fLiteral".into(),
            value: 0.25,
        }));
        assert!(lines.contains(&Instruction::ParameterSize {
            parameter: "fSize".into(),
            target: "Half".into(),
            height: true,
        }));
        assert!(lines.contains(&Instruction::TextureFromResource {
            parameter: "Decal0".into(),
            resource: "Half".into(),
        }));
        assert!(lines.contains(&Instruction::Run {
            semantic: "Blur".into()
        }));
        assert!(matches!(
            &stage.filters[1].instructions[0],
            Instruction::Copy { from_back_buffer: true, filter: 6, destination, .. } if destination == "Half"
        ));
        let negative = FILE.replace("fLiteral = 0.25", "fLiteral = -0.25");
        assert!(read_frame_effects(negative.as_bytes()).expect("read").is_empty());
    }

    /// The builder's destructor (0x004698E0) tears down the list it holds its effects in, and only that list
    /// (0x004698E9 to std::list's _Tidy). The effects are copied out before the shim frees its builder, so what a
    /// reader holds survives that free. Dropping one reader's effects leaves another reader's effects whole.
    #[test]
    fn destroying_the_builder_frees_its_effects_and_only_its_own() {
        let first = read_frame_effects(FILE.as_bytes()).expect("read");
        let second = read_frame_effects(FILE.as_bytes()).expect("read");
        let kept = first[0].clone();
        drop(first);
        for e in [&second[0], &kept] {
            assert_eq!(e.id, "da_test");
            assert_eq!(e.requires, ["da_copybackbuffer"]);
            assert_eq!(e.resources.len(), 3);
            assert_eq!(e.stages.len(), 1);
            assert_eq!(e.stages[0].filters.len(), 2);
            assert_eq!(e.stages[0].filters[0].instructions.len(), 7);
            assert_eq!(e.stages[0].filters[1].instructions.len(), 1);
        }
        drop(second);
        assert_eq!(
            kept.resource("Half").and_then(|r| r.attribute("format")),
            Some("A8R8G8B8")
        );
    }
}
