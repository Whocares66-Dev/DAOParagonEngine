use super::{DEVICE_STATES, DeviceState, DeviceValue, SamplerType, SamplerValue};
use crate::tags;

const DEVICE_STATE_NAMES: [(&str, DeviceState); DEVICE_STATES] = [
    ("DS_ZENABLE", DeviceState::ZEnable),
    ("DS_FILLMODE", DeviceState::FillMode),
    ("DS_SHADEMODE", DeviceState::ShadeMode),
    ("DS_ZWRITEENABLE", DeviceState::ZWriteEnable),
    ("DS_ALPHATESTENABLE", DeviceState::AlphaTestEnable),
    ("DS_SRCBLEND", DeviceState::SrcBlend),
    ("DS_DESTBLEND", DeviceState::DestBlend),
    ("DS_CULLMODE", DeviceState::CullMode),
    ("DS_ZFUNC", DeviceState::ZFunc),
    ("DS_ALPHAREF", DeviceState::AlphaRef),
    ("DS_ALPHAFUNC", DeviceState::AlphaFunc),
    ("DS_ALPHABLENDENABLE", DeviceState::AlphaBlendEnable),
    ("DS_FOGENABLE", DeviceState::FogEnable),
    ("DS_FOGCOLOR", DeviceState::FogColor),
    ("DS_FOGTABLEMODE", DeviceState::FogTableMode),
    ("DS_FOGSTART", DeviceState::FogStart),
    ("DS_FOGEND", DeviceState::FogEnd),
    ("DS_FOGDENSITY", DeviceState::FogDensity),
    ("DS_RANGEFOGENABLE", DeviceState::RangeFogEnable),
    ("DS_STENCILENABLE", DeviceState::StencilEnable),
    ("DS_STENCILFAIL", DeviceState::StencilFail),
    ("DS_STENCILZFAIL", DeviceState::StencilZFail),
    ("DS_STENCILPASS", DeviceState::StencilPass),
    ("DS_STENCILFUNC", DeviceState::StencilFunc),
    ("DS_STENCILREF", DeviceState::StencilRef),
    ("DS_STENCILMASK", DeviceState::StencilMask),
    ("DS_STENCILWRITEMASK", DeviceState::StencilWriteMask),
    ("DS_CLIPPING", DeviceState::Clipping),
    ("DS_FOGVERTEXMODE", DeviceState::FogVertexMode),
    ("DS_CLIPPLANEENABLE", DeviceState::ClipPlaneEnable),
    ("DS_MULTISAMPLEANTIALIAS", DeviceState::MultisampleAntialias),
    ("DS_MULTISAMPLEMASK", DeviceState::MultisampleMask),
    ("DS_COLORWRITEMASK", DeviceState::ColorWriteMask),
    ("DS_BLENDOP", DeviceState::BlendOp),
    ("DS_SCISSORTESTENABLE", DeviceState::ScissorTestEnable),
    ("DS_SLOPESCALEDEPTHBIAS", DeviceState::SlopeScaleDepthBias),
    ("DS_TWOSIDEDSTENCILMODE", DeviceState::TwoSidedStencilMode),
    ("DS_CCW_STENCILFAIL", DeviceState::CcwStencilFail),
    ("DS_CCW_STENCILZFAIL", DeviceState::CcwStencilZFail),
    ("DS_CCW_STENCILPASS", DeviceState::CcwStencilPass),
    ("DS_CCW_STENCILFUNC", DeviceState::CcwStencilFunc),
    ("DS_COLORWRITEMASK1", DeviceState::ColorWriteMask1),
    ("DS_COLORWRITEMASK2", DeviceState::ColorWriteMask2),
    ("DS_COLORWRITEMASK3", DeviceState::ColorWriteMask3),
    ("DS_BLENDFACTOR", DeviceState::BlendFactor),
    ("DS_SRGBWRITEENABLE", DeviceState::SrgbWriteEnable),
    ("DS_DEPTHBIAS", DeviceState::DepthBias),
    ("DS_SEPARATEALPHABLENDENABLE", DeviceState::SeparateAlphaBlendEnable),
    ("DS_SRCBLENDALPHA", DeviceState::SrcBlendAlpha),
    ("DS_DESTBLENDALPHA", DeviceState::DestBlendAlpha),
    ("DS_BLENDOPALPHA", DeviceState::BlendOpAlpha),
];

const DEVICE_VALUE_NAMES: [(&str, DeviceValue); 49] = [
    ("ZBUFFERENABLE_FALSE", DeviceValue::ZBufferEnableFalse),
    ("ZBUFFERENABLE_TRUE", DeviceValue::ZBufferEnableTrue),
    ("ZBUFFER_USEW", DeviceValue::ZBufferUseW),
    ("FILL_POINT", DeviceValue::FillPoint),
    ("FILL_WIREFRAME", DeviceValue::FillWireframe),
    ("FILL_SOLID", DeviceValue::FillSolid),
    ("SHADE_FLAT", DeviceValue::ShadeFlat),
    ("SHADE_GOURAUD", DeviceValue::ShadeGouraud),
    ("BLEND_ZERO", DeviceValue::BlendZero),
    ("BLEND_ONE", DeviceValue::BlendOne),
    ("BLEND_SRCCOLOR", DeviceValue::BlendSrcColor),
    ("BLEND_INVSRCCOLOR", DeviceValue::BlendInvSrcColor),
    ("BLEND_SRCALPHA", DeviceValue::BlendSrcAlpha),
    ("BLEND_INVSRCALPHA", DeviceValue::BlendInvSrcAlpha),
    ("BLEND_DESTALPHA", DeviceValue::BlendDestAlpha),
    ("BLEND_INVDESTALPHA", DeviceValue::BlendInvDestAlpha),
    ("BLEND_DESTCOLOR", DeviceValue::BlendDestColor),
    ("BLEND_INVDESTCOLOR", DeviceValue::BlendInvDestColor),
    ("BLEND_SRCALPHASAT", DeviceValue::BlendSrcAlphaSat),
    ("BLEND_BLENDFACTOR", DeviceValue::BlendBlendFactor),
    ("BLEND_INVBLENDFACTOR", DeviceValue::BlendInvBlendFactor),
    ("CULL_NONE", DeviceValue::CullNone),
    ("CULL_CW", DeviceValue::CullCw),
    ("CULL_CCW", DeviceValue::CullCcw),
    ("CMP_NEVER", DeviceValue::CmpNever),
    ("CMP_LESS", DeviceValue::CmpLess),
    ("CMP_EQUAL", DeviceValue::CmpEqual),
    ("CMP_LESSEQUAL", DeviceValue::CmpLessEqual),
    ("CMP_GREATER", DeviceValue::CmpGreater),
    ("CMP_NOTEQUAL", DeviceValue::CmpNotEqual),
    ("CMP_GREATEREQUAL", DeviceValue::CmpGreaterEqual),
    ("CMP_ALWAYS", DeviceValue::CmpAlways),
    ("FOG_NONE", DeviceValue::FogNone),
    ("FOG_EXP", DeviceValue::FogExp),
    ("FOG_EXP2", DeviceValue::FogExp2),
    ("FOG_LINEAR", DeviceValue::FogLinear),
    ("STENCILOP_KEEP", DeviceValue::StencilOpKeep),
    ("STENCILOP_ZERO", DeviceValue::StencilOpZero),
    ("STENCILOP_REPLACE", DeviceValue::StencilOpReplace),
    ("STENCILOP_INCRSAT", DeviceValue::StencilOpIncrSat),
    ("STENCILOP_DECRSAT", DeviceValue::StencilOpDecrSat),
    ("STENCILOP_INVERT", DeviceValue::StencilOpInvert),
    ("STENCILOP_INCR", DeviceValue::StencilOpIncr),
    ("STENCILOP_DECR", DeviceValue::StencilOpDecr),
    ("BLENDOP_ADD", DeviceValue::BlendOpAdd),
    ("BLENDOP_SUBTRACT", DeviceValue::BlendOpSubtract),
    ("BLENDOP_REVSUBTRACT", DeviceValue::BlendOpRevSubtract),
    ("BLENDOP_MIN", DeviceValue::BlendOpMin),
    ("BLENDOP_MAX", DeviceValue::BlendOpMax),
];

const SAMPLER_TYPE_NAMES: [(&str, SamplerType); 11] = [
    ("SAMP_ADDRESSU", SamplerType::AddressU),
    ("SAMP_ADDRESSV", SamplerType::AddressV),
    ("SAMP_ADDRESSW", SamplerType::AddressW),
    ("SAMP_MAGFILTER", SamplerType::MagFilter),
    ("SAMP_MINFILTER", SamplerType::MinFilter),
    ("SAMP_MIPFILTER", SamplerType::MipFilter),
    ("SAMP_MIPMAPLODBIAS", SamplerType::MipMapLodBias),
    ("SAMP_MAXMIPLEVEL", SamplerType::MaxMipLevel),
    ("SAMP_SRGBTEXTURE", SamplerType::SrgbTexture),
    ("SAMP_ELEMENTINDEX", SamplerType::ElementIndex),
    ("SAMP_BORDERCOLOR", SamplerType::BorderColor),
];

const SAMPLER_VALUE_NAMES: [(&str, SamplerValue); 11] = [
    ("TEXADD_WRAP", SamplerValue::TexAddWrap),
    ("TEXADD_MIRROR", SamplerValue::TexAddMirror),
    ("TEXADD_CLAMP", SamplerValue::TexAddClamp),
    ("TEXADD_BORDER", SamplerValue::TexAddBorder),
    ("TEXADD_MIRRORONCE", SamplerValue::TexAddMirrorOnce),
    ("TEXFILT_NONE", SamplerValue::TexFiltNone),
    ("TEXFILT_POINT", SamplerValue::TexFiltPoint),
    ("TEXFILT_LINEAR", SamplerValue::TexFiltLinear),
    ("TEXFILT_ANISOTROPIC", SamplerValue::TexFiltAnisotropic),
    ("TEXFILT_PYRAMIDALQUAD", SamplerValue::TexFiltPyramidalQuad),
    ("TEXFILT_GAUSSIANQUAD", SamplerValue::TexFiltGaussianQuad),
];
fn find<T: Copy>(names: &[(&str, T)], text: &str) -> Option<T> {
    names.iter().find(|(n, _)| *n == text).map(|(_, code)| *code)
}

/// C's `strtol(text, nullptr, base)` with `base` 0 or 10.
pub(super) fn strtol(text: &str, base: u32) -> i64 {
    let s = text.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let (negative, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (radix, digits) = if base == 0 {
        if let Some(after) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X"))
            && after.as_bytes().first().is_some_and(u8::is_ascii_hexdigit)
        {
            (16u32, after)
        } else if rest.starts_with('0') {
            (8u32, rest)
        } else {
            (10u32, rest)
        }
    } else {
        (base, rest)
    };
    let mut magnitude: u64 = 0;
    let mut overflow = false;
    for b in digits.bytes() {
        let Some(digit) = (b as char).to_digit(radix) else {
            break;
        };
        match magnitude
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(u64::from(digit)))
        {
            Some(v) => magnitude = v,
            None => overflow = true,
        }
    }
    if negative {
        if overflow || magnitude > i64::MAX as u64 {
            i64::MIN
        } else {
            -(magnitude as i64)
        }
    } else if overflow || magnitude >= i64::MAX as u64 {
        i64::MAX
    } else {
        magnitude as i64
    }
}

/// The fallback of `0x004F98B0` and `0x004F9F10` for a text that is no name: `strtol` base 0, and if that is 0 then a
/// float's bits (`0x004F9DA6` to `0x004F9DCD`).
fn number_bits(text: &str) -> u32 {
    let whole = strtol(text, 0);
    if whole != 0 {
        return whole as u32;
    }
    let s = text.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let s = s.strip_prefix('+').unwrap_or(s);
    if let Some((real, _)) = tags::from_chars(s)
        && real != 0.0
    {
        return real.to_bits();
    }
    0
}

/// Returns an attribute's value with its name matched in any case: the engine compares attribute names with `__wcsicmp`
/// Returns the state a name (`"DS_CULLMODE"`) gives, matched whole and with case; `None` where the engine gives `-1`
/// and drops the entry.
pub fn parse_device_state(name: &str) -> Option<DeviceState> {
    find(&DEVICE_STATE_NAMES, name)
}

/// Returns the type a name (`"SAMP_ADDRESSU"`) gives. `SAMP_MAXANISOTROPY` gives `None`.
pub fn parse_sampler_type(name: &str) -> Option<SamplerType> {
    find(&SAMPLER_TYPE_NAMES, name)
}

/// Returns a `DeviceState`'s value as the engine takes it: a name (`"CULL_CW"`, `"TRUE"`, `"FALSE"`) matched whole
/// and with case; else the text as an integer (`strtol`, base 0, so `"1.0"` is `1` and `"0x10"` is `16`); if that is
/// `0`, as a float whose bits are returned. Text that parses to nothing is `0`.
pub fn parse_device_value(text: &str) -> u32 {
    if let Some(code) = find(&DEVICE_VALUE_NAMES, text) {
        return code as u32;
    }
    if text == "TRUE" {
        return 1;
    }
    if text == "FALSE" {
        return 0;
    }
    number_bits(text)
}

/// Returns a `SamplerState`'s value the same way, over the sampler names.
pub fn parse_sampler_value(text: &str) -> u32 {
    if let Some(code) = find(&SAMPLER_VALUE_NAMES, text) {
        return code as u32;
    }
    number_bits(text)
}
