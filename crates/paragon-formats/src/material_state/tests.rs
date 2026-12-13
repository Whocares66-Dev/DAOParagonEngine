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

#[test]
fn material_names_match_the_engine_codes_and_case() {
    let device_states = "DS_ZENABLE DS_FILLMODE DS_SHADEMODE DS_ZWRITEENABLE DS_ALPHATESTENABLE DS_SRCBLEND
        DS_DESTBLEND DS_CULLMODE DS_ZFUNC DS_ALPHAREF DS_ALPHAFUNC DS_ALPHABLENDENABLE DS_FOGENABLE
        DS_FOGCOLOR DS_FOGTABLEMODE DS_FOGSTART DS_FOGEND DS_FOGDENSITY DS_RANGEFOGENABLE
        DS_STENCILENABLE DS_STENCILFAIL DS_STENCILZFAIL DS_STENCILPASS DS_STENCILFUNC DS_STENCILREF
        DS_STENCILMASK DS_STENCILWRITEMASK DS_CLIPPING DS_FOGVERTEXMODE DS_CLIPPLANEENABLE
        DS_MULTISAMPLEANTIALIAS DS_MULTISAMPLEMASK DS_COLORWRITEMASK DS_BLENDOP DS_SCISSORTESTENABLE
        DS_SLOPESCALEDEPTHBIAS DS_TWOSIDEDSTENCILMODE DS_CCW_STENCILFAIL DS_CCW_STENCILZFAIL
        DS_CCW_STENCILPASS DS_CCW_STENCILFUNC DS_COLORWRITEMASK1 DS_COLORWRITEMASK2 DS_COLORWRITEMASK3
        DS_BLENDFACTOR DS_SRGBWRITEENABLE DS_DEPTHBIAS DS_SEPARATEALPHABLENDENABLE DS_SRCBLENDALPHA
        DS_DESTBLENDALPHA DS_BLENDOPALPHA";
    for (code, name) in device_states.split_ascii_whitespace().enumerate() {
        assert_eq!(parse_device_state(name).map(|v| v as usize), Some(code));
        assert_eq!(parse_device_state(&name.to_ascii_lowercase()), None);
    }
    let sampler_types = "SAMP_ADDRESSU SAMP_ADDRESSV SAMP_ADDRESSW SAMP_MAGFILTER SAMP_MINFILTER SAMP_MIPFILTER
        SAMP_MIPMAPLODBIAS SAMP_MAXMIPLEVEL SAMP_MAXANISOTROPY SAMP_SRGBTEXTURE SAMP_ELEMENTINDEX
        SAMP_BORDERCOLOR";
    for (code, name) in sampler_types.split_ascii_whitespace().enumerate() {
        assert_eq!(
            parse_sampler_type(name).map(|v| v as usize),
            (code != 8).then_some(code)
        );
        assert_eq!(parse_sampler_type(&name.to_ascii_lowercase()), None);
    }
    let device_values = "ZBUFFERENABLE_FALSE ZBUFFERENABLE_TRUE ZBUFFER_USEW FILL_POINT FILL_WIREFRAME FILL_SOLID
        SHADE_FLAT SHADE_GOURAUD BLEND_ZERO BLEND_ONE BLEND_SRCCOLOR BLEND_INVSRCCOLOR BLEND_SRCALPHA
        BLEND_INVSRCALPHA BLEND_DESTALPHA BLEND_INVDESTALPHA BLEND_DESTCOLOR BLEND_INVDESTCOLOR
        BLEND_SRCALPHASAT - - BLEND_BLENDFACTOR BLEND_INVBLENDFACTOR CULL_NONE CULL_CW CULL_CCW
        CMP_NEVER CMP_LESS CMP_EQUAL CMP_LESSEQUAL CMP_GREATER CMP_NOTEQUAL CMP_GREATEREQUAL
        CMP_ALWAYS FOG_NONE FOG_EXP FOG_EXP2 FOG_LINEAR STENCILOP_KEEP STENCILOP_ZERO
        STENCILOP_REPLACE STENCILOP_INCRSAT STENCILOP_DECRSAT STENCILOP_INVERT STENCILOP_INCR
        STENCILOP_DECR BLENDOP_ADD BLENDOP_SUBTRACT BLENDOP_REVSUBTRACT BLENDOP_MIN BLENDOP_MAX";
    for (code, name) in device_values.split_ascii_whitespace().enumerate() {
        if name == "-" {
            continue;
        }
        assert_eq!(DeviceValue::from_name(name).map(|v| v as u32), Some(code as u32));
        assert_eq!(parse_device_value(name), code as u32);
        assert_eq!(DeviceValue::from_name(&name.to_ascii_lowercase()), None);
    }
    let sampler_values = "TEXADD_WRAP TEXADD_MIRROR TEXADD_CLAMP TEXADD_BORDER TEXADD_MIRRORONCE TEXFILT_NONE
        TEXFILT_POINT TEXFILT_LINEAR TEXFILT_ANISOTROPIC TEXFILT_PYRAMIDALQUAD TEXFILT_GAUSSIANQUAD";
    for (code, name) in sampler_values.split_ascii_whitespace().enumerate() {
        assert_eq!(SamplerValue::from_name(name).map(|v| v as u32), Some(code as u32));
        assert_eq!(parse_sampler_value(name), code as u32);
        assert_eq!(SamplerValue::from_name(&name.to_ascii_lowercase()), None);
    }
}
