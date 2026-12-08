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

/// The render states a `DeviceState` names, by the index the engine keeps them at (`0x004F93B0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum DeviceState {
    ZEnable = 0,
    FillMode = 1,
    ShadeMode = 2,
    ZWriteEnable = 3,
    AlphaTestEnable = 4,
    SrcBlend = 5,
    DestBlend = 6,
    CullMode = 7,
    ZFunc = 8,
    AlphaRef = 9,
    AlphaFunc = 10,
    AlphaBlendEnable = 11,
    FogEnable = 12,
    FogColor = 13,
    FogTableMode = 14,
    FogStart = 15,
    FogEnd = 16,
    FogDensity = 17,
    RangeFogEnable = 18,
    StencilEnable = 19,
    StencilFail = 20,
    StencilZFail = 21,
    StencilPass = 22,
    StencilFunc = 23,
    StencilRef = 24,
    StencilMask = 25,
    StencilWriteMask = 26,
    Clipping = 27,
    FogVertexMode = 28,
    ClipPlaneEnable = 29,
    MultisampleAntialias = 30,
    MultisampleMask = 31,
    ColorWriteMask = 32,
    BlendOp = 33,
    ScissorTestEnable = 34,
    SlopeScaleDepthBias = 35,
    TwoSidedStencilMode = 36,
    CcwStencilFail = 37,
    CcwStencilZFail = 38,
    CcwStencilPass = 39,
    CcwStencilFunc = 40,
    ColorWriteMask1 = 41,
    ColorWriteMask2 = 42,
    ColorWriteMask3 = 43,
    BlendFactor = 44,
    SrgbWriteEnable = 45,
    DepthBias = 46,
    SeparateAlphaBlendEnable = 47,
    SrcBlendAlpha = 48,
    DestBlendAlpha = 49,
    BlendOpAlpha = 50,
}

/// The sampler states a `SamplerState` names, by the index the engine keeps them at (`0x004F9DE0`).
/// Index 8 is anisotropy, which the engine refuses to read from a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum SamplerType {
    AddressU = 0,
    AddressV = 1,
    AddressW = 2,
    MagFilter = 3,
    MinFilter = 4,
    MipFilter = 5,
    MipMapLodBias = 6,
    MaxMipLevel = 7,
    SrgbTexture = 9,
    ElementIndex = 10,
    BorderColor = 11,
}

/// The engine's own codes for the names a `DeviceState`'s `Value` may be (not Direct3D's; the driver maps them,
/// `0x004F98B0`). 19 and 20 have no name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DeviceValue {
    ZBufferEnableFalse = 0,
    ZBufferEnableTrue = 1,
    ZBufferUseW = 2,
    FillPoint = 3,
    FillWireframe = 4,
    FillSolid = 5,
    ShadeFlat = 6,
    ShadeGouraud = 7,
    BlendZero = 8,
    BlendOne = 9,
    BlendSrcColor = 10,
    BlendInvSrcColor = 11,
    BlendSrcAlpha = 12,
    BlendInvSrcAlpha = 13,
    BlendDestAlpha = 14,
    BlendInvDestAlpha = 15,
    BlendDestColor = 16,
    BlendInvDestColor = 17,
    BlendSrcAlphaSat = 18,
    BlendBlendFactor = 21,
    BlendInvBlendFactor = 22,
    CullNone = 23,
    CullCw = 24,
    CullCcw = 25,
    CmpNever = 26,
    CmpLess = 27,
    CmpEqual = 28,
    CmpLessEqual = 29,
    CmpGreater = 30,
    CmpNotEqual = 31,
    CmpGreaterEqual = 32,
    CmpAlways = 33,
    FogNone = 34,
    FogExp = 35,
    FogExp2 = 36,
    FogLinear = 37,
    StencilOpKeep = 38,
    StencilOpZero = 39,
    StencilOpReplace = 40,
    StencilOpIncrSat = 41,
    StencilOpDecrSat = 42,
    StencilOpInvert = 43,
    StencilOpIncr = 44,
    StencilOpDecr = 45,
    BlendOpAdd = 46,
    BlendOpSubtract = 47,
    BlendOpRevSubtract = 48,
    BlendOpMin = 49,
    BlendOpMax = 50,
}

/// The codes a `SamplerState`'s `Value` may name (`0x004F9F10`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SamplerValue {
    TexAddWrap = 0,
    TexAddMirror = 1,
    TexAddClamp = 2,
    TexAddBorder = 3,
    TexAddMirrorOnce = 4,
    TexFiltNone = 5,
    TexFiltPoint = 6,
    TexFiltLinear = 7,
    TexFiltAnisotropic = 8,
    TexFiltPyramidalQuad = 9,
    TexFiltGaussianQuad = 10,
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
