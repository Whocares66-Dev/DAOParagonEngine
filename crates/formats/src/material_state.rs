//! A material state file (`.sta`, stored as `<name>.sta.xml` in `states.erf`) and the rule the engine draws it by:
//! a state names some of the 51 render states (`DS_*`) and some sampler states (`SAMP_*`) of a stage or of a texture
//! parameter, and `DefaultState.sta` holds the values of all the others. A pass's effective state is the defaults with
//! the pass's named entries over them; the engine restores the defaults for what the next state does not name, so it
//! never inherits from the previous pass.
//!
//! Sources: DAOLib's reading (`src/dao/core/MaterialState.h`, `MaterialState.cpp`), and the GOG executable
//! (`MaterialState` and `MaterialStateManager`, 0x004F93B0 to 0x004FC2C0; the builder 0x0050E4F0).

use crate::tags;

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

fn find<T: Copy>(names: &[(&str, T)], text: &str) -> Option<T> {
    names.iter().find(|(n, _)| *n == text).map(|(_, code)| *code)
}

/// C's `strtol(text, nullptr, base)` with `base` 0 or 10.
fn strtol(text: &str, base: u32) -> i64 {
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
/// (`ReadAttributes` `0x0050DDE0`), and 8 shipped files write `value=`.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let wanted = name.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower.get(from..).and_then(|rest| rest.find(&wanted)) {
        let at = from + found;
        if at > 0
            && tags::space(tag.as_bytes()[at - 1])
            && let Some(value) = tags::attribute(&tag[at - 1..], &tag[at..at + wanted.len()])
        {
            return Some(value);
        }
        from = at + 1;
    }
    None
}

/// `wcstol(s, 0, 10)` (`0x008E642D`): the stage of a `SamplerState`, `-1` where it gives none.
fn stage_of(text: Option<&str>) -> i32 {
    text.map_or(-1, |s| strtol(s, 10) as i32)
}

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

#[derive(Default)]
struct Reader {
    out: State,
    seen: bool,
}

impl Reader {
    fn take(&mut self, tag: &str) {
        if tag.starts_with('/') {
            return;
        }
        let element = tags::element_of(tag);
        if element.eq_ignore_ascii_case("materialstate") {
            // The first one makes the state, a later one is ignored (0x0050EF0F-0x0050EF21);
            // its name is Name, or ID (0x0050E175).
            if !self.seen {
                self.seen = true;
                self.out.name = attr(tag, "Name").or_else(|| attr(tag, "ID")).unwrap_or_default();
            }
        } else if element == "DeviceState" && self.seen {
            self.device(tag);
        } else if element == "SamplerState" && self.seen {
            self.sampler(tag);
        }
    }

    fn device(&mut self, tag: &str) {
        let state_name = attr(tag, "State").unwrap_or_default();
        let Some(state) = parse_device_state(&state_name) else {
            self.out.dropped += 1;
            return;
        };
        let value_text = attr(tag, "Value").unwrap_or_default();
        self.out.device.push(DeviceEntry {
            state,
            value: parse_device_value(&value_text),
        });
    }

    fn sampler(&mut self, tag: &str) {
        let type_name = attr(tag, "State").unwrap_or_default();
        let Some(sampler_type) = parse_sampler_type(&type_name) else {
            self.out.dropped += 1;
            return;
        };
        let texture = attr(tag, "SamplerName").unwrap_or_default();
        let stage = if texture.is_empty() {
            stage_of(attr(tag, "Stage").as_deref())
        } else {
            0
        };
        if stage == -1 {
            self.out.dropped += 1;
            return;
        }
        let value_text = attr(tag, "Value").unwrap_or_default();
        self.out.samplers.push(SamplerEntry {
            stage,
            texture,
            sampler_type,
            value: parse_sampler_value(&value_text),
        });
    }

    fn done(self) -> Option<State> {
        self.seen.then_some(self.out)
    }
}

/// Reads a state file's bytes (a BOM and comments are fine); `None` where the text has no `MaterialState` element.
pub fn read(bytes: &[u8]) -> Option<State> {
    read_str(&String::from_utf8_lossy(bytes))
}

/// Reads a state file's text (a BOM and comments are fine); `None` where the text has no `MaterialState` element.
pub fn read_str(text: &str) -> Option<State> {
    let mut reader = Reader::default();
    for tag in tags::tags(text) {
        reader.take(tag);
    }
    reader.done()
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

fn place(values: &mut Values, entry: &SamplerEntry, unit: i32) {
    if unit >= 0 && (unit as usize) < SAMPLER_STAGES {
        values.sampler[unit as usize][entry.sampler_type as usize] = Some(entry.value);
    }
}

/// Returns a state's own entries as values, a later entry of the same state replacing an earlier. A texture-named
/// sampler is placed by `units`, and left out where that gives `None` or a unit outside `0..SAMPLER_STAGES`.
pub fn values_of(state: &State, units: impl Fn(&str) -> Option<i32>) -> Values {
    let mut values = Values::default();
    for entry in &state.device {
        values.device[entry.state as usize] = Some(entry.value);
    }
    for entry in &state.samplers {
        if entry.texture.is_empty() {
            place(&mut values, entry, entry.stage);
        } else if let Some(unit) = units(&entry.texture) {
            place(&mut values, entry, unit);
        }
    }
    values
}

/// Returns a state's samplers named by a texture, in the order first named, a later entry of the same name and type
/// replacing an earlier. Names are matched with case.
pub fn named_samplers(state: &State) -> Vec<NamedSampler> {
    let mut named: Vec<NamedSampler> = Vec::new();
    for entry in &state.samplers {
        if entry.texture.is_empty() {
            continue;
        }
        let slot = if let Some(existing) = named.iter_mut().find(|n| n.texture == entry.texture) {
            existing
        } else {
            named.push(NamedSampler {
                texture: entry.texture.clone(),
                values: [None; SAMPLER_TYPES],
            });
            named.last_mut().expect("just pushed")
        };
        slot.values[entry.sampler_type as usize] = Some(entry.value);
    }
    named
}

/// Returns what is set when a pass draws under its state: the defaults, with the entries the pass names over them.
/// Nothing of the state drawn before is kept, so a value an earlier state named and this one does not is back at the
/// default. The defaults' own texture-named samplers are not part of them.
pub fn effective(defaults: &State, pass: &State, units: impl Fn(&str) -> Option<i32>) -> Values {
    let mut values = values_of(defaults, |_| None);
    let named = values_of(pass, units);
    for (dst, src) in values.device.iter_mut().zip(named.device) {
        if src.is_some() {
            *dst = src;
        }
    }
    for (dst_stage, src_stage) in values.sampler.iter_mut().zip(named.sampler) {
        for (dst, src) in dst_stage.iter_mut().zip(src_stage) {
            if src.is_some() {
                *dst = src;
            }
        }
    }
    values
}

#[cfg(test)]
mod tests {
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
}
