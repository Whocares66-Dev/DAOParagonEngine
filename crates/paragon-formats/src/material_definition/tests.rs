use std::cell::RefCell;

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
    assert_eq!(
        m.matrix_value(),
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0
        ]
    );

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
#[test]
fn validation_calls_loads_for_each_semantic_in_file_order() {
    let def = read_str(
        r#"<Material>
        <Semantic Name="Old" ID="First&amp;Main">
            <Logic><Technique Name="First"><Pass Effect="first"/></Technique></Logic>
        </Semantic>
        <Semantic Name="Second">
            <Logic><Technique Name="Second"><Pass Effect="second"/></Technique></Logic>
        </Semantic>
        </Material>"#,
    )
    .unwrap();
    assert_eq!(def.semantics[0].name, "First&Main");
    let visited = RefCell::new(Vec::new());
    assert!(valid(&def, 0, false, |technique| {
        visited.borrow_mut().push(technique.name.clone());
        true
    }));
    assert_eq!(visited.into_inner(), ["First", "Second"]);
}
