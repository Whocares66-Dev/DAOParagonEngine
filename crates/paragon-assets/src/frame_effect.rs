//! Read the engine's frame effect files with cinematics-only effects disabled (0x00C1E8B7).

use crate::Result;
pub use ffx::{BindSubject, Effect as FrameEffectFile, Event, Filter, Instruction, Resource, ResourceKind, Stage};
use paragon_formats::frame_effect as ffx;

/// Effects in file order. A broken effect is dropped and a cinematics-only effect stops the file.
pub fn read_frame_effects(text_of_file: &[u8]) -> Result<Vec<FrameEffectFile>> {
    Ok(ffx::read(
        &String::from_utf8_lossy(text_of_file),
        ffx::Options::default(),
    ))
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
    fn frame_effect_preserves_the_files_resources_and_filter_instructions() {
        let effects = read_frame_effects(FILE.as_bytes()).expect("read");
        assert_eq!(effects.len(), 1);
        let e = &effects[0];
        assert_eq!(
            (e.id.as_str(), e.layer, e.min_lod, e.available),
            ("da_test", 7, 1, true)
        );
        assert_eq!(e.requirements.len(), 1);
        assert_eq!(e.requirements[0].id, "c");
        assert_eq!(e.requirements[0].effect_id, "da_copybackbuffer");
        assert_eq!(e.resources.len(), 3);
        let half = e.resource_named("Half").expect("the target");
        assert_eq!(half.kind, ResourceKind::RenderTarget);
        assert_eq!(half.attribute("width"), Some("BACKBUFFER_WIDTH/2"));
        assert_eq!(e.resource_named("Strength").map(|r| r.kind), Some(ResourceKind::Float));
        assert_eq!(e.resource_named("Width").map(|r| r.kind), Some(ResourceKind::Runtime));
        assert_eq!(half.attribute("format"), Some("A8R8G8B8"));
        assert_eq!(e.stages.len(), 1);
        let stage = &e.stages[0];
        assert_eq!(stage.filters.len(), 2);
        assert_eq!(stage.filters[1].instructions.len(), 1);
        assert_eq!(stage.event, Event::EndFrame);
        assert_eq!(stage.filters[0].material, "GaussianBlur");
        let lines = &stage.filters[0].instructions;
        assert_eq!(lines.len(), 7);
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
}
