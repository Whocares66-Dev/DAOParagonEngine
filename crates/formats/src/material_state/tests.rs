use super::*;

const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- comment -->
<MaterialState Name="Skin">
    <DeviceState State="DS_CULLMODE" Value="CULL_CW"/>
    <DeviceState State="DS_ZWRITEENABLE" value="FALSE"/>
    <DeviceState State="DS_ALPHABLENDENABLE" Value="TRUE"/>
    <DeviceState State="DS_DEPTHBIAS" Value="-0.0001"/>
    <DeviceState State="DS_ALPHAREF" Value="0x80"/>
    <DeviceState State="DS_UNKNOWN" Value="1"/>
    <SamplerState Stage="0" State="SAMP_ADDRESSU" Value="TEXADD_CLAMP"/>
    <SamplerState SamplerName="mml_tDiffuse" State="SAMP_MINFILTER" Value="TEXFILT_LINEAR"/>
    <SamplerState Stage="0" State="SAMP_MAXANISOTROPY" Value="8"/>
    <SamplerState State="SAMP_ADDRESSV" Value="TEXADD_WRAP"/>
</MaterialState>"#;

#[test]
fn reads_device_and_sampler_states_and_counts_dropped() {
    let state = read(SAMPLE.as_bytes()).unwrap();
    assert_eq!(state.name, "Skin");
    assert_eq!(state.dropped, 3); // DS_UNKNOWN, SAMP_MAXANISOTROPY, missing Stage
    assert_eq!(
        state.device,
        vec![
            DeviceEntry {
                state: DeviceState::CullMode,
                value: DeviceValue::CullCw as u32,
            },
            DeviceEntry {
                state: DeviceState::ZWriteEnable,
                value: 0,
            },
            DeviceEntry {
                state: DeviceState::AlphaBlendEnable,
                value: 1,
            },
            DeviceEntry {
                state: DeviceState::DepthBias,
                value: (-0.0001_f32).to_bits(),
            },
            DeviceEntry {
                state: DeviceState::AlphaRef,
                value: 0x80,
            },
        ]
    );
    assert_eq!(state.samplers.len(), 2);
    assert_eq!(state.samplers[0].stage, 0);
    assert!(state.samplers[0].texture.is_empty());
    assert_eq!(state.samplers[0].sampler_type, SamplerType::AddressU);
    assert_eq!(state.samplers[0].value, SamplerValue::TexAddClamp as u32);
    assert_eq!(state.samplers[1].texture, "mml_tDiffuse");
    assert_eq!(state.samplers[1].sampler_type, SamplerType::MinFilter);
    assert_eq!(state.samplers[1].value, SamplerValue::TexFiltLinear as u32);
}

#[test]
fn parses_values_as_names_integers_or_float_bits() {
    assert_eq!(parse_device_value("CULL_CCW"), DeviceValue::CullCcw as u32);
    assert_eq!(parse_device_value("TRUE"), 1);
    assert_eq!(parse_device_value("FALSE"), 0);
    assert_eq!(parse_device_value("1.0"), 1);
    assert_eq!(parse_device_value("0x10"), 16);
    assert_eq!(parse_device_value("0.5"), 0.5_f32.to_bits());
    assert_eq!(parse_device_value("-0.0"), 0);
    assert_eq!(parse_device_value("nonsense"), 0);
    assert_eq!(
        parse_sampler_value("TEXFILT_ANISOTROPIC"),
        SamplerValue::TexFiltAnisotropic as u32
    );
    assert_eq!(parse_sampler_type("SAMP_MAXANISOTROPY"), None);
}

#[test]
fn effective_overlays_pass_on_defaults_and_ignores_default_named_samplers() {
    let defaults = read_str(
        r#"<MaterialState ID="DefaultState">
                <DeviceState State="DS_CULLMODE" Value="CULL_CCW"/>
                <DeviceState State="DS_ZENABLE" Value="ZBUFFERENABLE_TRUE"/>
                <SamplerState Stage="0" State="SAMP_ADDRESSU" Value="TEXADD_WRAP"/>
                <SamplerState SamplerName="ignored" State="SAMP_ADDRESSV" Value="TEXADD_MIRROR"/>
            </MaterialState>"#,
    )
    .unwrap();
    assert_eq!(defaults.name, "DefaultState");

    let pass = read_str(
        r#"<MaterialState Name="Pass">
                <DeviceState State="DS_CULLMODE" Value="CULL_NONE"/>
                <SamplerState SamplerName="mml_tDiffuse" State="SAMP_ADDRESSU" Value="TEXADD_CLAMP"/>
                <SamplerState SamplerName="mml_tDiffuse" State="SAMP_ADDRESSV" Value="TEXADD_BORDER"/>
            </MaterialState>"#,
    )
    .unwrap();

    let eff = effective(&defaults, &pass, |name| match name {
        "mml_tDiffuse" => Some(0),
        "ignored" => Some(0),
        _ => None,
    });
    assert_eq!(
        eff.device[DeviceState::CullMode as usize],
        Some(DeviceValue::CullNone as u32)
    );
    assert_eq!(
        eff.device[DeviceState::ZEnable as usize],
        Some(DeviceValue::ZBufferEnableTrue as u32)
    );
    assert_eq!(
        eff.sampler[0][SamplerType::AddressU as usize],
        Some(SamplerValue::TexAddClamp as u32)
    );
    assert_eq!(
        eff.sampler[0][SamplerType::AddressV as usize],
        Some(SamplerValue::TexAddBorder as u32)
    );

    let named = named_samplers(&pass);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].texture, "mml_tDiffuse");
    assert_eq!(
        named[0].values[SamplerType::AddressU as usize],
        Some(SamplerValue::TexAddClamp as u32)
    );
    assert_eq!(
        named[0].values[SamplerType::AddressV as usize],
        Some(SamplerValue::TexAddBorder as u32)
    );
}

#[test]
fn resource_names_and_file_name_for_match_engine() {
    assert!(valid_resource_name(""));
    assert!(valid_resource_name("Skin_01-(a).sta.xml"));
    assert!(!valid_resource_name("Skin 01.sta.xml"));
    assert_eq!(file_name_for("Skin.sta"), "Skin.sta.xml");
    assert_eq!(file_name_for("bad name.sta"), "DefaultState.sta.xml");
    assert_eq!(
        file_name_for("a_very_long_state_file_name_past_32.sta"),
        "DefaultState.sta.xml"
    );
    assert_eq!(read_str("<Other/>"), None);
}
