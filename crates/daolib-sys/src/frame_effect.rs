//! A frame effect file (core's `dao/core/FrameEffect.h`, DAOLib #292, its `dev/FRAME_EFFECTS.md`): the effects a
//! `.ffx.xml` holds as the engine's builder (FBEffectBuilderXML2, 0x004698E0) holds them: resources, requirements, stages
//! by event, each filter's instructions. Copied out of the shim into Rust values, as the other wrappers are.

use crate::{Result, ffi, last_error, text};
use std::ffi::c_char;
use std::ptr::null;

/// A resource element's kind, by the engine's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    RenderTarget,
    BackBuffer,
    Float,
    Vector4f,
    Runtime,
}

impl ResourceKind {
    fn of(kind: i32) -> Self {
        match kind {
            1 => Self::BackBuffer,
            3 => Self::Float,
            4 => Self::Vector4f,
            5 => Self::Runtime,
            _ => Self::RenderTarget,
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

impl Event {
    fn of(event: i32) -> Self {
        match event {
            0 => Self::Start,
            1 => Self::Stop,
            2 => Self::BeginFrame,
            3 => Self::EndFrame,
            5 => Self::StaticGeomStart,
            6 => Self::StaticGeomEnd,
            7 => Self::MotionGeometryStart,
            8 => Self::MotionGeometryEnd,
            9 => Self::DistortionMaskEnd,
            10 => Self::UserDefined,
            _ => Self::Other,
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

/// The effects of a `.ffx.xml`'s text, in file order, what the engine would hold with its cinematics flag off (0x00C1E8B7):
/// a broken effect not there, nothing after a cinematics-only one.
pub fn read_frame_effects(text_of_file: &[u8]) -> Result<Vec<FrameEffectFile>> {
    let raw = unsafe { ffi::dl_ffx_read(text_of_file.as_ptr().cast::<c_char>(), text_of_file.len(), 0) };
    if raw.is_null() {
        return Err(last_error());
    }
    let effects = (0..unsafe { ffi::dl_ffx_effect_count(raw) })
        .map(|e| effect_at(raw, e))
        .collect();
    unsafe { ffi::dl_ffx_free(raw) };
    Ok(effects)
}

fn effect_at(raw: *const ffi::Ffx, e: u32) -> FrameEffectFile {
    // SAFETY: a plain C struct of numbers and pointers, zero a valid value for all.
    let mut info: ffi::dl_ffx_effect_info = unsafe { std::mem::zeroed() };
    unsafe { ffi::dl_ffx_effect(raw, e, &mut info) };
    let resources = (0..info.resources)
        .map(|r| {
            let (mut kind, mut id, mut index, mut attributes) = (0, null(), 1, 0);
            unsafe { ffi::dl_ffx_resource(raw, e, r, &mut kind, &mut id, &mut index, &mut attributes) };
            Resource {
                kind: ResourceKind::of(kind),
                id: text(id),
                index,
                attributes: (0..attributes)
                    .map(|a| {
                        let (mut name, mut value) = (null(), null());
                        unsafe { ffi::dl_ffx_resource_attribute(raw, e, r, a, &mut name, &mut value) };
                        (text(name), text(value))
                    })
                    .collect(),
            }
        })
        .collect();
    let requires = (0..info.requirements)
        .map(|r| {
            let (mut id, mut effect) = (null(), null());
            unsafe { ffi::dl_ffx_requirement(raw, e, r, &mut id, &mut effect) };
            text(effect)
        })
        .collect();
    let stages = (0..info.stages)
        .map(|s| {
            let (mut id, mut event, mut filters) = (null(), 0, 0);
            unsafe { ffi::dl_ffx_stage(raw, e, s, &mut id, &mut event, &mut filters) };
            Stage {
                id: text(id),
                event: Event::of(event),
                filters: (0..filters).map(|f| filter_at(raw, e, s, f)).collect(),
            }
        })
        .collect();
    FrameEffectFile {
        id: text(info.id),
        layer: info.layer,
        min_lod: info.min_lod,
        cinematics: info.cinematics != 0,
        available: info.available != 0,
        resources,
        requires,
        stages,
    }
}

fn filter_at(raw: *const ffi::Ffx, e: u32, s: u32, f: u32) -> Filter {
    let (mut id, mut material, mut count) = (null(), null(), 0);
    unsafe { ffi::dl_ffx_filter(raw, e, s, f, &mut id, &mut material, &mut count) };
    Filter {
        id: text(id),
        material: text(material),
        instructions: (0..count)
            .map(|at| {
                // SAFETY: as above.
                let mut i: ffi::dl_ffx_instruction_info = unsafe { std::mem::zeroed() };
                unsafe { ffi::dl_ffx_instruction(raw, e, s, f, at, &mut i) };
                instruction_of(&i)
            })
            .collect(),
    }
}

fn instruction_of(i: &ffi::dl_ffx_instruction_info) -> Instruction {
    let (name, other) = (text(i.name), text(i.other));
    match i.kind {
        0 => Instruction::SetResource {
            resource: name,
            value: i.value,
        },
        1 => Instruction::ParameterFromResource {
            parameter: name,
            resource: other,
            kind: ResourceKind::of(i.number),
        },
        2 => Instruction::TextureFromResource {
            parameter: name,
            resource: other,
        },
        3 => Instruction::ParameterValue {
            parameter: name,
            value: i.value,
        },
        4 => Instruction::ParameterSize {
            parameter: name,
            target: other,
            height: i.flag != 0,
        },
        5 => Instruction::Copy {
            source: name,
            destination: other,
            filter: i.number,
            from_back_buffer: i.flag != 0,
        },
        6 => Instruction::Bind {
            subject: match i.flag {
                1 => BindSubject::BackBuffer,
                2 => BindSubject::Unbind,
                _ => BindSubject::Resource(name),
            },
            slot: i.number,
            viewport: i.viewport,
        },
        7 => Instruction::Run { semantic: name },
        _ => Instruction::Dump {
            target: name,
            path: other,
        },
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
    /// (0x004698E9 to std::list's _Tidy). The effects are copied out before the shim frees its builder, so what a reader
    /// holds survives that free. Dropping one reader's effects leaves another reader's effects whole.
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
