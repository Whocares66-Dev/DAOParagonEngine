use super::*;

#[test]
fn reads_escaped_attributes_and_filter_lines_with_mixed_line_endings() {
    let xml = concat!(
        "<Effect id='A&amp;B'><Resources>",
        "<target id='T&amp;0' format='&quot;rgba&quot;'/>",
        "</Resources><Implementation><Stage id='Main' event='Start'>",
        "<Filter id='Pass' material='m&apos;a'>",
        "<![CDATA[Texture = T&0]]>\r\nGain = 2\r<![CDATA[run semantic A&B\n]]>",
        "</Filter></Stage></Implementation></Effect>",
    );
    let effects = read(xml, Options::default());
    assert_eq!(effects.len(), 1);
    let effect = &effects[0];
    assert_eq!(effect.id, "A&B");
    assert_eq!(effect.resources[0].attribute("FORMAT"), Some("\"rgba\""));
    let filter = &effect.stages[0].filters[0];
    assert_eq!(filter.material, "m'a");
    assert_eq!(
        filter.instructions,
        [
            Instruction::TextureFromResource {
                parameter: "Texture".into(),
                resource: "T&0".into(),
            },
            Instruction::ParameterValue {
                parameter: "Gain".into(),
                value: 2.0,
            },
            Instruction::Run { semantic: "A&B".into() }
        ]
    );
}

/// FBEffectBuilderXML2 (0x0046A360, 0x00469CA0) passes each Expat callback straight to
/// OnCharacterData (0x00469BA0). In CDATA, the entity spelling is part of the resource name.
#[test]
fn filter_cdata_preserves_entity_text() {
    let xml = concat!(
        "<Effect id='E'><Resources><target id='T&amp;amp;0'/></Resources>",
        "<Implementation><Stage id='Main' event='EndFrame'><Filter id='Pass'>",
        "<![CDATA[bind T&amp;0 at 0]]>",
        "</Filter></Stage></Implementation></Effect>",
    );
    let effects = read(xml, Options::default());
    assert_eq!(effects.len(), 1);
    assert_eq!(
        effects[0].stages[0].filters[0].instructions,
        [Instruction::Bind {
            subject: BindSubject::Resource,
            resource: "T&amp;0".into(),
            index: 0,
            viewport: ViewportMode::Original,
        }]
    );
}

/// Outside CDATA, Expat passes "Texture = T", "&" and "0" separately. The first chunk fails
/// FBParseAssignment (0x00460590) because no target T exists. OnCharacterData then enters state 10.
#[test]
fn an_entity_splitting_a_resource_name_stops_the_effect() {
    let xml = concat!(
        "<Effect id='E'><Resources><target id='T&amp;0'/></Resources>",
        "<Implementation><Stage id='Main' event='EndFrame'><Filter id='Pass'>",
        "Texture = T&amp;0",
        "</Filter></Stage></Implementation></Effect>",
    );
    assert!(read(xml, Options::default()).is_empty());
}

/// FBParseAssignment (0x00460590) fails a nonnumeric write to an existing resource.
/// OnCharacterData (0x00469BA0) then stops the file before this effect is added.
#[test]
fn invalid_resource_assignment_stops_the_effect() {
    let xml = concat!(
        "<Effect id='Bloom'><Resources><float id='Threshold' value='0.8'/></Resources>",
        "<Implementation><Stage id='Main' event='EndFrame'><Filter id='Pass1'>",
        "Threshold = 0.75\nThreshold = notanumber",
        "</Filter></Stage></Implementation></Effect>",
    );
    assert!(read(xml, Options::default()).is_empty());
}

#[test]
fn reads_complete_effect_with_resources_requirements_and_instructions() {
    let xml = r#"<?xml version="1.0"?>
<!-- comment -->
<FrameBufferEffects>
  <Effect id="Bloom" layer="10" minlod="2" availability="1">
    <Resources>
      <target id="Half" format="A16B16G16R16F" scale="0.5"/>
      <target id="Half" format="duplicate_dropped"/>
      <backbuffer id="BB" index="1"/>
      <backbuffer id="Extra" index="3"/>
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
          bind Extra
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
    assert_eq!(e.resources.len(), 6);
    assert_eq!(e.resources[0].id, "Half");
    assert_eq!(e.resources[0].attributes.len(), 2);
    assert_eq!(e.resources[1].kind, ResourceKind::BackBuffer);
    // GetPreallocatedResource (0x00455AC0) only provides a surface for index 1.
    // Bind the extra slot without reading its height or copying a viewport from it.
    assert_eq!((e.resources[1].index, e.resources[2].index), (1, 3));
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
                index: 1,
                viewport: ViewportMode::Stored,
            },
            Instruction::Bind {
                subject: BindSubject::Resource,
                resource: "Extra".into(),
                index: 3,
                viewport: ViewportMode::Original,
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
