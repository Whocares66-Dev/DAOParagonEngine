//! Compile effect-file resources and ordered EndFrame instructions.

use super::render_target;
use crate::render::frame_draw::{Input, SEMANTICS};
use bevy::prelude::warn;
use paragon_assets::{BindSubject, FrameEffectEvent, FrameEffectFile, FrameEffectInstruction, FrameEffectResourceKind};
use paragon_core::rendering::frame_effects::effect_file::{
    Draw, FloatResource, Program, RenderTarget, Runtime, Source, Step, Surface, TargetSize, Texture, engine_value,
    fb_eclipse_resource_set_attribute, float_default,
};
use std::collections::HashMap;

/// An effect's file as a program: its resources, and its `EndFrame` stages' filters in order. A semantic with no ported
/// shader draws nothing, and is said once here.
pub(crate) fn compile(file: &FrameEffectFile) -> Program {
    let mut floats = Vec::new();
    let mut vectors = Vec::new();
    let mut runtimes = Vec::new();
    let mut targets = Vec::new();
    for resource in &file.resources {
        match resource.kind {
            FrameEffectResourceKind::Runtime => {
                if let Some(runtime) = fb_eclipse_resource_set_attribute(&resource.attributes) {
                    runtimes.push((resource.id.clone(), runtime));
                }
            }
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
    let steps = compile_steps(file, &floats, &vectors, &runtimes, &targets);
    Program {
        id: file.id.clone(),
        // The word as the file gives it, held and compared unsigned (`FrameBufferEffect` +0x80, the sort 0x00456900).
        layer: file.layer as u32,
        min_lod: file.min_lod,
        available: file.available,
        floats,
        vectors,
        runtimes,
        requires: file.requirements.iter().map(|r| r.effect_id.clone()).collect(),
        targets,
        steps,
    }
}

/// Bindings belong to a filter; the destination surface persists across filters and stages.
fn compile_steps(
    file: &FrameEffectFile,
    floats: &[FloatResource],
    vectors: &[(String, [f32; 4])],
    runtimes: &[(String, Runtime)],
    targets: &[TargetSize],
) -> Vec<Step> {
    let target_named = |name: &str| targets.iter().find(|t| t.name.as_ref() == name).map(|t| t.name.clone());
    let surface_named = |name: &str| target_named(name).map(Surface::Target);
    let mut steps = Vec::new();
    let mut bound = Surface::BackBuffer;
    let mut assigned: HashMap<&str, Source> = HashMap::new();
    let mut textures: HashMap<&str, Texture> = HashMap::new();
    for filter in file
        .stages
        .iter()
        .filter(|s| s.event == FrameEffectEvent::EndFrame)
        .flat_map(|s| &s.filters)
    {
        assigned.clear();
        // BindTargetToFilter 0x0045D2F0: a texture line binds as the file is read and is no instruction of the filter
        // (its caller 0x00460590 queues nothing for it), so every run of the filter reads the target wherever the
        // line stands; a texture parameter already bound keeps its first target. A back buffer resource is the
        // scene's depth (index 1), which the depth of field's shaders read from the depth buffer.
        textures.clear();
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
                    } else if let Some((_, runtime)) = runtimes.iter().find(|(n, _)| n == resource) {
                        Source::Runtime(*runtime)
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
                FrameEffectInstruction::Bind {
                    subject,
                    resource,
                    index,
                    ..
                } => match subject {
                    // FBParseBind 0x00460CE0: `bind backbuffer` makes FBIBindBackBuffer 0x0045E820, which is given no
                    // slot (0x0046101C) and binds the main target when run (0x0045E9D0), so an `at N` read with it
                    // changes nothing.
                    BindSubject::BackBuffer => bound = Surface::BackBuffer,
                    // Slot 1 is the second target (`bind null at 1`), which Paragon's depth buffer stands in for.
                    _ if *index != 0 => {}
                    BindSubject::Resource => {
                        if let Some(surface) = surface_named(resource) {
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
                    let input = |wanted: Input| match wanted {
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
                        inputs: row.inputs.map(input),
                        values,
                    }));
                }
                // SetResource makes no shipped EndFrame line; dump is a debug aid.
                FrameEffectInstruction::SetResource { .. } | FrameEffectInstruction::Dump { .. } => {}
            }
        }
    }
    steps
}
