//! A material state file (`.sta`, stored as `<name>.sta.xml` in `states.erf`) and the rule the engine draws it by:
//! a state names some of the 51 render states (`DS_*`) and some sampler states (`SAMP_*`) of a stage or of a texture
//! parameter, and `DefaultState.sta` holds the values of all the others. A pass's effective state is the defaults with
//! the pass's named entries over them; the engine restores the defaults for what the next state does not name, so it
//! never inherits from the previous pass.
//!
//! Sources: DAOLib's reading (`src/dao/core/MaterialState.h`, `MaterialState.cpp`), and the GOG executable
//! (`MaterialState` and `MaterialStateManager`, 0x004F93B0 to 0x004FC2C0; the builder 0x0050E4F0).

mod codes;
mod reader;
#[cfg(test)]
mod tests;
mod values;

pub use codes::{parse_device_state, parse_device_value, parse_sampler_type, parse_sampler_value};
pub use reader::{read, read_str};
pub use values::{effective, named_samplers, values_of};

/// Number of render states a `DeviceState` may name.
pub const DEVICE_STATES: usize = 51;
/// Number of sampler state slots per stage (index 8 is anisotropy, refused by the engine).
pub const SAMPLER_TYPES: usize = 12;
/// Number of sampler stages.
pub const SAMPLER_STAGES: usize = 16;

macro_rules! named_codes {
    ($(#[$doc:meta])* $name:ident, $repr:ident { $( $variant:ident = $code:literal => $text:literal, )* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr($repr)]
        pub enum $name {
            $( $variant = $code, )*
        }

        impl $name {
            fn from_name(text: &str) -> Option<Self> {
                match text {
                    $( $text => Some(Self::$variant), )*
                    _ => None,
                }
            }
        }
    };
}

named_codes! {
    /// The render states a `DeviceState` names, by the index the engine keeps them at (`0x004F93B0`).
    DeviceState, usize {
        ZEnable = 0 => "DS_ZENABLE",
        FillMode = 1 => "DS_FILLMODE",
        ShadeMode = 2 => "DS_SHADEMODE",
        ZWriteEnable = 3 => "DS_ZWRITEENABLE",
        AlphaTestEnable = 4 => "DS_ALPHATESTENABLE",
        SrcBlend = 5 => "DS_SRCBLEND",
        DestBlend = 6 => "DS_DESTBLEND",
        CullMode = 7 => "DS_CULLMODE",
        ZFunc = 8 => "DS_ZFUNC",
        AlphaRef = 9 => "DS_ALPHAREF",
        AlphaFunc = 10 => "DS_ALPHAFUNC",
        AlphaBlendEnable = 11 => "DS_ALPHABLENDENABLE",
        FogEnable = 12 => "DS_FOGENABLE",
        FogColor = 13 => "DS_FOGCOLOR",
        FogTableMode = 14 => "DS_FOGTABLEMODE",
        FogStart = 15 => "DS_FOGSTART",
        FogEnd = 16 => "DS_FOGEND",
        FogDensity = 17 => "DS_FOGDENSITY",
        RangeFogEnable = 18 => "DS_RANGEFOGENABLE",
        StencilEnable = 19 => "DS_STENCILENABLE",
        StencilFail = 20 => "DS_STENCILFAIL",
        StencilZFail = 21 => "DS_STENCILZFAIL",
        StencilPass = 22 => "DS_STENCILPASS",
        StencilFunc = 23 => "DS_STENCILFUNC",
        StencilRef = 24 => "DS_STENCILREF",
        StencilMask = 25 => "DS_STENCILMASK",
        StencilWriteMask = 26 => "DS_STENCILWRITEMASK",
        Clipping = 27 => "DS_CLIPPING",
        FogVertexMode = 28 => "DS_FOGVERTEXMODE",
        ClipPlaneEnable = 29 => "DS_CLIPPLANEENABLE",
        MultisampleAntialias = 30 => "DS_MULTISAMPLEANTIALIAS",
        MultisampleMask = 31 => "DS_MULTISAMPLEMASK",
        ColorWriteMask = 32 => "DS_COLORWRITEMASK",
        BlendOp = 33 => "DS_BLENDOP",
        ScissorTestEnable = 34 => "DS_SCISSORTESTENABLE",
        SlopeScaleDepthBias = 35 => "DS_SLOPESCALEDEPTHBIAS",
        TwoSidedStencilMode = 36 => "DS_TWOSIDEDSTENCILMODE",
        CcwStencilFail = 37 => "DS_CCW_STENCILFAIL",
        CcwStencilZFail = 38 => "DS_CCW_STENCILZFAIL",
        CcwStencilPass = 39 => "DS_CCW_STENCILPASS",
        CcwStencilFunc = 40 => "DS_CCW_STENCILFUNC",
        ColorWriteMask1 = 41 => "DS_COLORWRITEMASK1",
        ColorWriteMask2 = 42 => "DS_COLORWRITEMASK2",
        ColorWriteMask3 = 43 => "DS_COLORWRITEMASK3",
        BlendFactor = 44 => "DS_BLENDFACTOR",
        SrgbWriteEnable = 45 => "DS_SRGBWRITEENABLE",
        DepthBias = 46 => "DS_DEPTHBIAS",
        SeparateAlphaBlendEnable = 47 => "DS_SEPARATEALPHABLENDENABLE",
        SrcBlendAlpha = 48 => "DS_SRCBLENDALPHA",
        DestBlendAlpha = 49 => "DS_DESTBLENDALPHA",
        BlendOpAlpha = 50 => "DS_BLENDOPALPHA",
    }
}

named_codes! {
    /// The sampler states a `SamplerState` names, by the index the engine keeps them at (`0x004F9DE0`).
    /// Index 8 is anisotropy, which the engine refuses to read from a file.
    SamplerType, usize {
        AddressU = 0 => "SAMP_ADDRESSU",
        AddressV = 1 => "SAMP_ADDRESSV",
        AddressW = 2 => "SAMP_ADDRESSW",
        MagFilter = 3 => "SAMP_MAGFILTER",
        MinFilter = 4 => "SAMP_MINFILTER",
        MipFilter = 5 => "SAMP_MIPFILTER",
        MipMapLodBias = 6 => "SAMP_MIPMAPLODBIAS",
        MaxMipLevel = 7 => "SAMP_MAXMIPLEVEL",
        SrgbTexture = 9 => "SAMP_SRGBTEXTURE",
        ElementIndex = 10 => "SAMP_ELEMENTINDEX",
        BorderColor = 11 => "SAMP_BORDERCOLOR",
    }
}

named_codes! {
    /// The engine's own codes for the names a `DeviceState`'s `Value` may be (not Direct3D's; the driver maps them,
    /// `0x004F98B0`). 19 and 20 have no name.
    DeviceValue, u32 {
        ZBufferEnableFalse = 0 => "ZBUFFERENABLE_FALSE",
        ZBufferEnableTrue = 1 => "ZBUFFERENABLE_TRUE",
        ZBufferUseW = 2 => "ZBUFFER_USEW",
        FillPoint = 3 => "FILL_POINT",
        FillWireframe = 4 => "FILL_WIREFRAME",
        FillSolid = 5 => "FILL_SOLID",
        ShadeFlat = 6 => "SHADE_FLAT",
        ShadeGouraud = 7 => "SHADE_GOURAUD",
        BlendZero = 8 => "BLEND_ZERO",
        BlendOne = 9 => "BLEND_ONE",
        BlendSrcColor = 10 => "BLEND_SRCCOLOR",
        BlendInvSrcColor = 11 => "BLEND_INVSRCCOLOR",
        BlendSrcAlpha = 12 => "BLEND_SRCALPHA",
        BlendInvSrcAlpha = 13 => "BLEND_INVSRCALPHA",
        BlendDestAlpha = 14 => "BLEND_DESTALPHA",
        BlendInvDestAlpha = 15 => "BLEND_INVDESTALPHA",
        BlendDestColor = 16 => "BLEND_DESTCOLOR",
        BlendInvDestColor = 17 => "BLEND_INVDESTCOLOR",
        BlendSrcAlphaSat = 18 => "BLEND_SRCALPHASAT",
        BlendBlendFactor = 21 => "BLEND_BLENDFACTOR",
        BlendInvBlendFactor = 22 => "BLEND_INVBLENDFACTOR",
        CullNone = 23 => "CULL_NONE",
        CullCw = 24 => "CULL_CW",
        CullCcw = 25 => "CULL_CCW",
        CmpNever = 26 => "CMP_NEVER",
        CmpLess = 27 => "CMP_LESS",
        CmpEqual = 28 => "CMP_EQUAL",
        CmpLessEqual = 29 => "CMP_LESSEQUAL",
        CmpGreater = 30 => "CMP_GREATER",
        CmpNotEqual = 31 => "CMP_NOTEQUAL",
        CmpGreaterEqual = 32 => "CMP_GREATEREQUAL",
        CmpAlways = 33 => "CMP_ALWAYS",
        FogNone = 34 => "FOG_NONE",
        FogExp = 35 => "FOG_EXP",
        FogExp2 = 36 => "FOG_EXP2",
        FogLinear = 37 => "FOG_LINEAR",
        StencilOpKeep = 38 => "STENCILOP_KEEP",
        StencilOpZero = 39 => "STENCILOP_ZERO",
        StencilOpReplace = 40 => "STENCILOP_REPLACE",
        StencilOpIncrSat = 41 => "STENCILOP_INCRSAT",
        StencilOpDecrSat = 42 => "STENCILOP_DECRSAT",
        StencilOpInvert = 43 => "STENCILOP_INVERT",
        StencilOpIncr = 44 => "STENCILOP_INCR",
        StencilOpDecr = 45 => "STENCILOP_DECR",
        BlendOpAdd = 46 => "BLENDOP_ADD",
        BlendOpSubtract = 47 => "BLENDOP_SUBTRACT",
        BlendOpRevSubtract = 48 => "BLENDOP_REVSUBTRACT",
        BlendOpMin = 49 => "BLENDOP_MIN",
        BlendOpMax = 50 => "BLENDOP_MAX",
    }
}

named_codes! {
    /// The codes a `SamplerState`'s `Value` may name (`0x004F9F10`).
    SamplerValue, u32 {
        TexAddWrap = 0 => "TEXADD_WRAP",
        TexAddMirror = 1 => "TEXADD_MIRROR",
        TexAddClamp = 2 => "TEXADD_CLAMP",
        TexAddBorder = 3 => "TEXADD_BORDER",
        TexAddMirrorOnce = 4 => "TEXADD_MIRRORONCE",
        TexFiltNone = 5 => "TEXFILT_NONE",
        TexFiltPoint = 6 => "TEXFILT_POINT",
        TexFiltLinear = 7 => "TEXFILT_LINEAR",
        TexFiltAnisotropic = 8 => "TEXFILT_ANISOTROPIC",
        TexFiltPyramidalQuad = 9 => "TEXFILT_PYRAMIDALQUAD",
        TexFiltGaussianQuad = 10 => "TEXFILT_GAUSSIANQUAD",
    }
}

/// A single `DeviceState` entry in a state file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceEntry {
    pub state: DeviceState,
    pub value: u32,
}

/// A sampler state of a stage, or of the texture parameter a shader samples (`texture` non-empty), whose unit is found
/// when the shader is bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamplerEntry {
    /// The unit; unused where `texture` is named.
    pub stage: i32,
    /// The `SamplerName`; empty for a stage's entry.
    pub texture: String,
    pub sampler_type: SamplerType,
    pub value: u32,
}

/// A state file as it says it, entries in file order. Entries the engine drops (a state or type name it does not know,
/// every `SAMP_MAXANISOTROPY`) are left out, and `dropped` counts them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub name: String,
    pub device: Vec<DeviceEntry>,
    pub samplers: Vec<SamplerEntry>,
    pub dropped: usize,
}

/// The values of all render states and sampler states at once; `None` where nothing names them (the engine's
/// `0x7FFFFFFF`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Values {
    pub device: [Option<u32>; DEVICE_STATES],
    pub sampler: [[Option<u32>; SAMPLER_TYPES]; SAMPLER_STAGES],
}

impl Default for Values {
    fn default() -> Self {
        Self {
            device: [None; DEVICE_STATES],
            sampler: [[None; SAMPLER_TYPES]; SAMPLER_STAGES],
        }
    }
}

/// The sampler states a state names for one texture parameter, by its `SamplerName`; `None` where it names none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedSampler {
    pub texture: String,
    pub values: [Option<u32>; SAMPLER_TYPES],
}

/// Returns whether a resource name has only `0-9`, `a-z`, `A-Z`, `_`, `-`, `(`, `)`, `.` in it; an empty one has.
pub fn valid_resource_name(name: &str) -> bool {
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'(' | b')' | b'.'))
}

/// Returns the resource a state asked for by name loads: `"<name>.xml"`, or `"DefaultState.sta.xml"` where that has
/// more than 32 characters or is not a valid resource name.
pub fn file_name_for(name: &str) -> String {
    let file = format!("{name}.xml");
    if file.len() > 0x20 || !valid_resource_name(&file) {
        return "DefaultState.sta.xml".to_owned();
    }
    file
}
