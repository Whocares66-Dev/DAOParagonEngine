//! What an effect's file says, as the renderer's builder reads it: an effect's layer, its detail floor and its
//! availability, its float and vector parameters with their file values, the effects it requires, its targets and the
//! steps of its end-of-frame stage. The rest of the area takes an effect as this [`Program`]; reading the install's
//! `<name>.ffx.xml` and compiling it is the host's ([`EffectFiles`]).
//!
//! The attribute rules here are the builder's (`FBEffectBuilderXML2` and each resource's `SetAttribute`): a target's size
//! and flags (`FBRenderTargetResource::ParseAttribute` 0x00461640, `ParseSize` 0x0045DA20), a float's default clamped by a
//! range written before it (`FBFloat32Resource::SetAttribute` 0x0045DDE0), an engine value's word
//! (`FBEclipseResource::SetAttribute` 0x0045DF70), and the float a material's usage provides (`ProvideFloatParameter`
//! 0x004F88C0). They are the renderer's grammar, not the game's rules: the game's side starts at [`Program`].

use crate::rendering::frame_target::{self, Created, SharedTargets};
use std::collections::HashMap;
use std::sync::Arc;

/// What an engine's value (`runtime`) comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    BackBufferWidth,
    BackBufferHeight,
    EffectTime,
    FocalPlane,
    ApplicationTime,
    /// The frame's real seconds (`g_graphics+0x3C`, which AdvanceApplicationTime 0x0052AE8B stores paused or not).
    FrameTime,
    CameraNear,
}

/// A target's width or height as the file writes it (ParseSize 0x0045DA20): under 11 characters a plain number; else a first
/// token of `backbuffer_width` or `backbuffer_height` (anything else is 0) with one `*n` or `/n`, truncating, `/0` the base;
/// `+` and `-` are ignored.
pub fn parse_size(text: &str, width: u32, height: u32) -> u32 {
    if text.len() < 11 {
        return text.trim().parse().unwrap_or(0);
    }
    let separators = [' ', '\t', '/', '+', '*', '-'];
    let token = text.split(separators).find(|t| !t.is_empty()).unwrap_or("");
    let base = if token.eq_ignore_ascii_case("backbuffer_width") {
        width
    } else if token.eq_ignore_ascii_case("backbuffer_height") {
        height
    } else {
        0
    };
    let operand = |at: usize| -> u32 {
        text[at + 1..]
            .split(separators)
            .find(|t| !t.is_empty())
            .and_then(|t| t.parse().ok())
            .unwrap_or(0)
    };
    if let Some(at) = text.find('*') {
        base * operand(at)
    } else if let Some(at) = text.find('/') {
        match operand(at) {
            0 => base,
            n => base / n,
        }
    } else {
        base
    }
}

/// `D3DDriver::D3DGraphicsDriver::SetClearColor` (0x00868490, driver slot 12): the ARGB dword `Clear` uses (+0x104) from
/// a colour's four floats. Each is multiplied by 255 (the double at 0x00AF6EA8) under the caller's control word (each
/// FMUL comes before the FLDCW that sets the truncation), then stored with the rounding set to truncate (0xC00), toward
/// zero; its low byte is the channel: red in bits 16 to 23, green 8 to 15, blue 0 to 7, alpha 24 to 31. So 0.5 is 127
/// and 0.705 is 179.
///
/// The product is taken as a float's: the device is created without D3DCREATE_FPU_PRESERVE (0x2: `ChooseBehaviorFlags`
/// 0x00865610 gives 0x40, or 0x20 with 0x10, and `ResetDevice` passes them whole to `CreateDevice` at 0x00865D67), so
/// Direct3D leaves the x87 at single precision. For a colour of 0 to 1 the width changes no byte: no float under a
/// 255th has a product that rounds up to it.
///
/// Left: the control word's save and restores (FNSTCW 0x0086849D, FLDCW 0x008684BC, 0x008684E7, 0x00868516,
/// 0x00868543) and the scratch qword on the stack are how the compiler converts a float to an integer; a product past
/// an i64 (FISTP's indefinite, whose low byte is 0) is no colour.
pub fn set_clear_color(red: f32, green: f32, blue: f32, alpha: f32) -> u32 {
    let byte = |c: f32| u32::from((c * 255.0) as i64 as u8);
    byte(alpha) << 24 | byte(red) << 16 | byte(green) << 8 | byte(blue)
}

/// The red, green, blue and alpha of an ARGB dword as [`set_clear_color`] packs it, each of 255.
pub fn clear_color_channels(argb: u32) -> [f32; 4] {
    [16, 8, 0, 24].map(|shift| ((argb >> shift) & 0xFF) as f32 / 255.0)
}

/// A target's flag (+0x4C) for a `format` attribute (0x00461695).
pub const TARGET_FORMAT: u32 = 0x1;
/// A target's flag for a `depth` attribute of a depth buffer of its own (0x004616E8).
pub const TARGET_DEPTH: u32 = 0x2;
/// A target's flag for `depth="backbuffer"`, the back buffer's depth (0x004616DF).
pub const TARGET_BACKBUFFER_DEPTH: u32 = 0x4;
/// A target's flag for `shared="true"` (0x00461777).
pub const TARGET_SHARED: u32 = 0x10;
/// A target's flag for `width="backbuffer_width"` exactly (0x00461719).
pub const TARGET_BACKBUFFER_WIDTH: u32 = 0x20;
/// A target's flag for `height="backbuffer_height"` exactly (0x0046174A).
pub const TARGET_BACKBUFFER_HEIGHT: u32 = 0x40;
/// A target's flag for an `autoclear` attribute (0x004617B1).
pub const TARGET_AUTOCLEAR: u32 = 0x80;
/// A target's depth format (+0x50) as the constructor's InitFields sets it (0x0045DD85).
pub const DEPTH_FORMAT_DEFAULT: u32 = 0x1B;
/// The depth format a `depth` attribute sets for any word but `d24x8` (0x004616B6, `EAX + 0x1C` with EAX 0).
pub const DEPTH_FORMAT: u32 = 0x1C;
/// The depth format `depth="d24x8"` sets (0x004616C5).
pub const DEPTH_FORMAT_D24X8: u32 = 0x1D;
/// A surface's format (+0x3C) before a `format` attribute, and for a word not listed (ReadBackBufferSize 0x0045DA0F,
/// SetAttribute 0x0045DBF0).
pub const FORMAT_DEFAULT: u32 = 3;

/// A surface's format by its file's word, matched without regard to case (IFBGenericSurfaceResource::SetAttribute
/// 0x0045DBF0); any other word is [`FORMAT_DEFAULT`].
const FORMATS: [(&str, u32); 9] = [
    ("a16b16g16r16", 0xB),
    ("a16b16g16r16f", 0x21),
    ("a32b32g32r32f", 0x24),
    ("g16r16", 0x9),
    ("g16r16f", 0x20),
    ("g32r32f", 0x23),
    ("r32f", 0x22),
    ("r8g8b8", 0x2),
    ("l8", 0xC),
];

/// A render target's resource as its file's attributes leave it (FBRenderTargetResource, 0x78 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderTarget {
    /// The width as the file writes it (+0x2C, which ParseSize 0x0045DA20 fills at parse; Paragon parses it each frame
    /// with [`parse_size`]). The back buffer's to begin with (ReadBackBufferSize 0x0045D9D0).
    pub width: String,
    /// The height, as the width (+0x30).
    pub height: String,
    /// +0x3C.
    pub format: u32,
    /// +0x4C: the `TARGET_` flags.
    pub flags: u32,
    /// +0x50.
    pub depth_format: u32,
    /// +0x60..+0x6C: the autoclear colour, the origin (0, 0, 0, 1) to begin with (the constructor 0x00458620,
    /// Math::Vector4f::GetOrigin at 0x004586AB).
    pub clear: [f32; 4],
}

impl Default for RenderTarget {
    /// The constructor's (0x00458620) and its InitFields' (0x0045DD80).
    fn default() -> Self {
        Self {
            width: "backbuffer_width".to_owned(),
            height: "backbuffer_height".to_owned(),
            format: FORMAT_DEFAULT,
            flags: 0,
            depth_format: DEPTH_FORMAT_DEFAULT,
            clear: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl RenderTarget {
    /// A target's resource from its attributes in the file's order (each through
    /// [`Self::fb_render_target_resource_parse_attribute`]).
    pub fn from_attributes(attributes: &[(String, String)]) -> Self {
        let mut target = Self::default();
        for (name, value) in attributes {
            target.fb_render_target_resource_parse_attribute(name, value);
        }
        target
    }

    /// One attribute of a target (FBRenderTargetResource::ParseAttribute 0x00461640), names and words matched without
    /// regard to case. The surface's own first ([`Self::ifb_generic_surface_resource_set_attribute`]), then: `format` sets
    /// [`TARGET_FORMAT`]; `depth` sets the depth format ([`DEPTH_FORMAT_D24X8`] for `d24x8`, else [`DEPTH_FORMAT`]) and
    /// [`TARGET_BACKBUFFER_DEPTH`] for `backbuffer`, else [`TARGET_DEPTH`]; `width` of `backbuffer_width` and `height` of
    /// `backbuffer_height` set their flags; `shared` of `true` sets [`TARGET_SHARED`]; `autoclear` sets
    /// [`TARGET_AUTOCLEAR`] and reads up to four numbers into the clear colour by a wide stream's `>> float` (0x00454300),
    /// the first that fails leaving it and those after it as they were.
    /// Left: `properties` (ApplyProperties 0x0045EC30), which copies a registered shared target's size and format at
    /// parse, where Paragon's targets are registered as they are drawn (frame_draw.rs).
    pub fn fb_render_target_resource_parse_attribute(&mut self, name: &str, value: &str) {
        self.ifb_generic_surface_resource_set_attribute(name, value);
        let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        if is(name, "format") {
            self.flags |= TARGET_FORMAT;
        } else if is(name, "depth") {
            self.depth_format = if is(value, "d24x8") {
                DEPTH_FORMAT_D24X8
            } else {
                DEPTH_FORMAT
            };
            self.flags |= if is(value, "backbuffer") {
                TARGET_BACKBUFFER_DEPTH
            } else {
                TARGET_DEPTH
            };
        } else if is(name, "width") {
            if is(value, "backbuffer_width") {
                self.flags |= TARGET_BACKBUFFER_WIDTH;
            }
        } else if is(name, "height") {
            if is(value, "backbuffer_height") {
                self.flags |= TARGET_BACKBUFFER_HEIGHT;
            }
        } else if is(name, "shared") && is(value, "true") {
            self.flags |= TARGET_SHARED;
        } else if is(name, "autoclear") {
            self.flags |= TARGET_AUTOCLEAR;
            // 0x004617DA-0x0046180C: while the stream is not at its end and the slot is within +0x6C.
            let mut rest = value;
            for slot in &mut self.clear {
                match read_float(&mut rest) {
                    Some(v) => *slot = v,
                    None => break,
                }
            }
        }
    }

    /// A surface's own attributes (IFBGenericSurfaceResource::SetAttribute 0x0045DBF0): `width` and `height` set the
    /// size as written, `format` the format by [`FORMATS`]; each sets anew, so the last decides.
    fn ifb_generic_surface_resource_set_attribute(&mut self, name: &str, value: &str) {
        if name.eq_ignore_ascii_case("width") {
            self.width = value.to_owned();
        } else if name.eq_ignore_ascii_case("height") {
            self.height = value.to_owned();
        } else if name.eq_ignore_ascii_case("format") {
            self.format = FORMATS
                .iter()
                .find(|(word, _)| value.eq_ignore_ascii_case(word))
                .map_or(FORMAT_DEFAULT, |&(_, format)| format);
        }
    }
}

/// The next float a wide string stream reads, `basic_istream<wchar_t>::operator>>(float&)` 0x00454300 (the MSVC
/// `num_get`): C white space skipped, then a sign, digits, a point and digits, and an exponent with its sign and digits;
/// no digit before the exponent, or an exponent with none, fails, and the stream reads nothing after a failure. `rest`
/// is left after the number.
fn read_float(rest: &mut &str) -> Option<f32> {
    let s = rest.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let b = s.as_bytes();
    let digits = |from: usize| from + b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut at = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let whole = digits(at);
    let mut seen = whole > at;
    at = whole;
    if b.get(at) == Some(&b'.') {
        let fraction = digits(at + 1);
        seen |= fraction > at + 1;
        at = fraction;
    }
    if !seen {
        return None;
    }
    if matches!(b.get(at), Some(b'e' | b'E')) {
        let sign = at + 1 + usize::from(matches!(b.get(at + 1), Some(b'+' | b'-')));
        at = digits(sign);
        if at == sign {
            return None;
        }
    }
    let value = s[..at].parse().ok()?;
    *rest = &s[at..];
    Some(value)
}

/// A runtime resource's value by the file's word (0x0045DF70).
pub fn runtime_of(value: &str) -> Option<Runtime> {
    match value.to_ascii_lowercase().as_str() {
        "backbuffer_width" => Some(Runtime::BackBufferWidth),
        "backbuffer_height" => Some(Runtime::BackBufferHeight),
        "effect_time" => Some(Runtime::EffectTime),
        "scene_focalplane" => Some(Runtime::FocalPlane),
        _ => None,
    }
}

/// A runtime resource's value as its file's attributes set it (FBEclipseResource::SetAttribute 0x0045DF70): each `value`
/// attribute (name matched without regard to case) sets it anew, to its word's runtime value or to none (4, 0x0045DF94),
/// so the last one decides. `expose` and `range` set the editor's flag and a range nothing reads, and change no value.
/// The method is the runtime resource's own (it writes its own +0x2C), so compile asks it of a `<runtime>` resource only:
/// a target's attributes go to FBRenderTargetResource::ParseAttribute 0x00461640, which has no such words.
/// Left: the dirty byte +0x28 (0x0045DFFC), since a runtime source is read fresh each frame; `expose`'s +0x29 and +0x8
/// (0x0045E02D) and `range`'s +0x34/+0x38 (0x0045E065), which nothing in Paragon reads.
pub fn fb_eclipse_resource_set_attribute(attributes: &[(String, String)]) -> Option<Runtime> {
    attributes
        .iter()
        .rfind(|(name, _)| name.eq_ignore_ascii_case("value"))
        .and_then(|(_, value)| runtime_of(value))
}

/// A float usage's id as MaterialInternalParamTemp::SetUsage 0x00509870 gives it: `FlipbookCoord`.
pub const USAGE_FLIPBOOK_COORD: i32 = 0xF;
/// The usage whose value is the render context's current shader parameter (+0x144), a frame effect's float resource
/// (Graphics::ProvideFloatParameter 0x004F88C0, which reads it by FBFloat32Resource::GetValue 0x0045EDB0). No instruction
/// holds the id: the switch indexes its case bytes at 0x004F8950 by the usage less FlipbookCoord's 0xF (0x004F88C4), and
/// entry 4 of them leads to the case at 0x004F8904 (the decompile's `case 0x13`, read from that table).
pub const USAGE_FRAME_EFFECT_FLOAT: i32 = USAGE_FLIPBOOK_COORD + 4;
/// `ApplicationTime`'s usage (SetUsage 0x00509870).
pub const USAGE_APPLICATION_TIME: i32 = 0x29;
/// `FocalPlane`'s usage (SetUsage 0x00509870).
pub const USAGE_FOCAL_PLANE: i32 = 0x2A;
/// `FrameTime`'s usage (SetUsage 0x00509870).
pub const USAGE_FRAME_TIME: i32 = 0x2B;

/// Where a float parameter's value comes from by its usage (Graphics::ProvideFloatParameter 0x004F88C0): FlipbookCoord the
/// render context's +0xE0, a frame effect's float the resource its line set (FBFloat32Resource::GetValue 0x0045EDB0),
/// ApplicationTime the double at `g_graphics+0x40` made a float, FocalPlane g_sceneFocalPlane 0x00BF2200, FrameTime
/// `g_graphics+0x3C`; any other usage provides nothing (0x004F8932), and the caller sets the parameter another way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatParameter {
    /// The render context's flipbook frame (+0xE0), a particle's: no frame effect's.
    FlipbookCoord,
    /// The frame effect's float resource its line bound.
    FrameEffectFloat,
    /// An engine value.
    Runtime(Runtime),
}

/// The float a usage provides (Graphics::ProvideFloatParameter 0x004F88C0), None where it provides none (0x004F8932).
pub fn provide_float_parameter(usage: i32) -> Option<FloatParameter> {
    match usage {
        USAGE_FLIPBOOK_COORD => Some(FloatParameter::FlipbookCoord),
        USAGE_FRAME_EFFECT_FLOAT => Some(FloatParameter::FrameEffectFloat),
        USAGE_APPLICATION_TIME => Some(FloatParameter::Runtime(Runtime::ApplicationTime)),
        USAGE_FOCAL_PLANE => Some(FloatParameter::Runtime(Runtime::FocalPlane)),
        USAGE_FRAME_TIME => Some(FloatParameter::Runtime(Runtime::FrameTime)),
        _ => None,
    }
}

/// A value the engine gives a shader itself, by the parameter's usage word: ApplicationTime, FocalPlane and FrameTime
/// (their usages' ids by SetUsage 0x00509870, their values by [`provide_float_parameter`]), and the camera's near plane
/// Paragon's depth buffer needs where the game's second target holds the distance (dof.rs). A usage word selects its
/// usage in any case, as SetUsage compares it (ECString::EqualsNoCase, 0x00509ACB, 0x00509B03, 0x00509B1F); CameraNear
/// is Paragon's own name, no usage's, and is matched as written.
pub fn engine_value(name: &str) -> Option<Runtime> {
    let usage = if name.eq_ignore_ascii_case("ApplicationTime") {
        USAGE_APPLICATION_TIME
    } else if name.eq_ignore_ascii_case("FocalPlane") {
        USAGE_FOCAL_PLANE
    } else if name.eq_ignore_ascii_case("FrameTime") {
        USAGE_FRAME_TIME
    } else if name == "CameraNear" {
        return Some(Runtime::CameraNear);
    } else {
        return None;
    };
    match provide_float_parameter(usage) {
        Some(FloatParameter::Runtime(runtime)) => Some(runtime),
        _ => None,
    }
}

/// The width a float resource's range must pass for its `value` to be clamped to it (0x00AE7714, compared at 0x0045DE2E).
pub const RANGE_LEAST: f32 = 1e-6;

/// One `%f` of the C runtime's `swscanf` (0x008E6A43, as SetAttribute 0x0045DDE0 reads a range at 0x0045DF61): C white
/// space skipped, then a sign and digits with at most one point, and None where no digit is. An `e` or `E` after them is
/// taken from the text with its sign and whatever digits follow, and with no digits it adds nothing to the number
/// (`2e 3` is 2, then 3). No `d` exponent, `inf` or `nan`. The number, a double made a float, and the text after it.
pub fn scan_f32(text: &str) -> Option<(f32, &str)> {
    let text = text.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(end);
    end += whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits(end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return None;
    }
    let mut number = end;
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(end + 1 + sign);
        end += 1 + sign + exponent;
        if exponent > 0 {
            number = end;
        }
    }
    Some((text[..number].parse::<f64>().unwrap_or(0.0) as f32, &text[end..]))
}

/// A float resource's value as its file's attributes set it, in the file's order (FBFloat32Resource::SetAttribute
/// 0x0045DDE0): `range` read by `swscanf(.., "%f %f", low, high)` (0x0045DF5B, see [`scan_f32`]), each bound kept where
/// its number is missing and the second unread when the first is; `value` by `__wtof` 0x008E19CD (the C runtime's string
/// to double, [`crate::scripting::strings::wcstod_f32`]: 0 where no number starts, an `e`, `E`, `d` or `D` exponent, a double made a
/// float), clamped to the range as it stands then unless that is no wider than 1e-6 (or not a number). A range written
/// after its value, as every shipped file does, clamps nothing. Left: the dirty byte +0x28 (0x0045DE49), which has the
/// exe upload the value again, where Paragon's instances hold their floats themselves; and `expose` (+0x29 and +0x8,
/// 0x0045DED6) and `animatable` (+0x2A, 0x0045DF34), the toolset's flags, which change no value and which nothing in
/// Paragon reads.
pub fn float_default(attributes: &[(String, String)]) -> f32 {
    let (mut low, mut high, mut result) = (0.0f32, 0.0f32, 0.0f32);
    for (name, text) in attributes {
        if name.eq_ignore_ascii_case("range") {
            if let Some((first, rest)) = scan_f32(text) {
                low = first;
                if let Some((second, _)) = scan_f32(rest) {
                    high = second;
                }
            }
        } else if name.eq_ignore_ascii_case("value") {
            let value = crate::scripting::strings::wcstod_f32(text);
            // 0x0045DE36: no clamp where the width is below, at or unordered with the least.
            result = if (low - high).abs().partial_cmp(&RANGE_LEAST) != Some(std::cmp::Ordering::Greater) {
                value
            } else if value <= low {
                low
            } else if high <= value {
                high
            } else {
                value
            };
        }
    }
    result
}

/// A surface a step draws to or copies.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    BackBuffer,
    Target(Arc<str>),
}

/// A texture a draw reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Texture {
    None,
    Target(Arc<str>),
    SaturateMask,
    EffectMask,
    Curve,
}

/// Where a parameter takes its value from when its filter runs (the assignment parser 0x00460590).
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Literal(f32),
    Float(usize),
    Vector(usize),
    Runtime(Runtime),
    TargetSize(Arc<str>, bool),
}

/// A filter's `run`: a semantic drawn over the full-screen quad (FBIRunSemantic 0x0045D890).
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<Source>,
}

/// A step of an effect's `EndFrame` stage.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Copy { source: Surface, destination: Surface },
    Draw(Draw),
}

/// A render target an effect names, sized by its attributes: a shared one is shared by name between effects
/// (0x00458E50), any other is each instance's own (FBRenderTargetResource::Create 0x00461C00).
#[derive(Clone, Debug, PartialEq)]
pub struct TargetSize {
    pub name: Arc<str>,
    pub width: String,
    pub height: String,
    /// `shared="true"`, either word in any case (flag 0x10, ParseAttribute 0x00461640).
    pub shared: bool,
    /// Whether the target makes a texture of its own: it gives a `format`, or a `depth` other than `backbuffer` (flags 1
    /// and 2, ParseAttribute 0x00461640, tested by Create 0x00461C00 at 0x00461C5E).
    pub own_texture: bool,
}

/// A load's own copy of a program read. The engine reads the file anew at each load (LoadEffectFile 0x0045F1D0 makes a
/// builder each time, 0x0045F28C), so FBRenderTargetResource::Create 0x00461C00 runs for each load's own resources: a
/// shared target is the one registered under its name at the file's reading (adopted at 0x00461C54), and an unshared
/// one, never registered (0x00461DC6), makes a texture of its own (0x00461D03), which only that load's instance draws
/// into and reads. The copy has each unshared target renamed to its own texture's name throughout.
pub fn loaded(program: Arc<Program>, shared_targets: &mut SharedTargets) -> Arc<Program> {
    if program.targets.iter().all(|t| t.shared) {
        return program;
    }
    let mut own = Arc::unwrap_or_clone(program);
    let mut renamed: HashMap<Arc<str>, Arc<str>> = HashMap::new();
    for target in own.targets.iter().filter(|t| !t.shared) {
        let created = shared_targets.fb_render_target_resource_create(&frame_target::RenderTarget {
            name: &target.name,
            shared: target.shared,
            own_texture: target.own_texture,
        });
        if let Created::Made(texture) = created {
            renamed.insert(target.name.clone(), texture.into());
        }
    }
    let rename = |name: &mut Arc<str>| {
        if let Some(to) = renamed.get(name) {
            *name = to.clone();
        }
    };
    let surface = |s: &mut Surface| {
        if let Surface::Target(name) = s {
            rename(name);
        }
    };
    for target in &mut own.targets {
        rename(&mut target.name);
    }
    for step in &mut own.steps {
        match step {
            Step::Copy { source, destination } => {
                surface(source);
                surface(destination);
            }
            Step::Draw(draw) => {
                surface(&mut draw.into);
                for input in &mut draw.inputs {
                    if let Texture::Target(name) = input {
                        rename(name);
                    }
                }
                for value in &mut draw.values {
                    if let Source::TargetSize(name, _) = value {
                        rename(name);
                    }
                }
            }
        }
    }
    Arc::new(own)
}

/// A float parameter (`FBFloat32Resource`) and the value its file gives it.
#[derive(Clone, Debug)]
pub struct FloatResource {
    pub name: String,
    pub value: f32,
}

/// An effect's file made ready: what one instance of it is made from.
#[derive(Clone, Debug)]
pub struct Program {
    /// The effect's name (`FrameBufferEffect` +0x08), which a list's `Find` 0x00456CA0 matches without regard to case.
    pub id: String,
    /// The list's sort key (+0x80), an unsigned word: the sort compares it unsigned (`ja` at 0x00456930 and 0x0045695C),
    /// so a file's negative layer sorts after every other.
    pub layer: u32,
    /// The lowest detail level at which the effect runs (+0x84, compared signed by `Run` 0x004600B0).
    pub min_lod: i32,
    /// The effect runs with the frame effects option off too (+0x88, `SendEvent` 0x00456C10).
    pub available: bool,
    pub floats: Vec<FloatResource>,
    pub vectors: Vec<(String, [f32; 4])>,
    /// The engine values (`FBEclipseResource`, kind 5) by their names: whether `Time` is the effect's time decides
    /// whether a cut's action or the colour fade holds it ([`Program::holds_time`]).
    pub runtimes: Vec<(String, Runtime)>,
    /// The effects its file names in `<requires>`, in the file's order.
    pub requires: Vec<String>,
    pub targets: Vec<TargetSize>,
    pub steps: Vec<Step>,
}

impl Program {
    /// Whether an owner that holds `Time` holds this effect's time. A cut's action and the colour fade find `Time` and
    /// mark it held only when it is an engine value (kind 5: 0x007DC038 in the action's constructor 0x007DBB60,
    /// 0x0064C77E in `ScreenFade::CreateEffects` 0x0064C630); held, a frame no longer moves it and the owner writes it.
    /// Paragon keeps one effect time an instance, so it is held where `Time` is that effect time.
    pub fn holds_time(&self) -> bool {
        self.runtimes
            .iter()
            .any(|(name, runtime)| name == "Time" && *runtime == Runtime::EffectTime)
    }
}

/// What reads an effect's file for the lists.
pub trait EffectFiles {
    /// `LoadEffectFile` (0x0045F1D0): the file `<name>.ffx.xml` read and made a program, its targets put through
    /// FBRenderTargetResource::Create 0x00461C00 as they are read (`shared_targets`); none where the game has no such
    /// file or it cannot be read. Asked once for a name: the lists keep what it answers.
    fn load_effect_file(&mut self, name: &str, shared_targets: &mut SharedTargets) -> Option<Arc<Program>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SetClearColor 0x00868490 stores each float times 255 with the x87 rounding set to truncate (0xC00): toward
    /// zero, not to the nearest.
    #[test]
    fn a_clear_channel_is_its_float_times_255_truncated() {
        assert_eq!(set_clear_color(0.0, 0.0, 0.5, 0.0), 127);
        assert_eq!(set_clear_color(0.0, 0.0, 0.705, 0.0), 179);
        assert_eq!(set_clear_color(0.0, 0.0, 1.0, 0.0), 255);
        assert_eq!(set_clear_color(0.0, 0.0, 0.999, 0.0), 254);
        assert_eq!(set_clear_color(0.0, 0.0, 0.0, 0.0), 0);
    }

    /// The dword at +0x104 is ARGB: the 4th argument the top byte, then the 1st, the 2nd and the 3rd (0x008684E2 to
    /// 0x0086853B).
    #[test]
    fn the_clear_color_packs_the_fourth_argument_first_then_the_first_three() {
        assert_eq!(set_clear_color(1.0, 0.0, 0.0, 0.0), 0x00FF_0000);
        assert_eq!(set_clear_color(0.0, 1.0, 0.0, 0.0), 0x0000_FF00);
        assert_eq!(set_clear_color(0.0, 0.0, 1.0, 0.0), 0x0000_00FF);
        assert_eq!(set_clear_color(0.0, 0.0, 0.0, 1.0), 0xFF00_0000);
        assert_eq!(set_clear_color(0.5, 0.5, 0.5, 0.705), 0xB37F_7F7F);
    }

    /// Only each product's low byte is kept (MOVZX byte at 0x008684B8, 0x0086850D, 0x00868537; the 4th shifted out
    /// past bit 31): no clamp, a value out of 0..1 wraps and never reaches a neighbouring channel.
    #[test]
    fn a_clear_channel_out_of_range_wraps_to_its_low_byte() {
        // 2.0 is 510, 0x1FE; -0.1 is -25, 0xE7 as a byte.
        assert_eq!(set_clear_color(0.0, 2.0, 0.0, 0.0), 0x0000_FE00);
        assert_eq!(set_clear_color(0.0, 0.0, -0.1, 0.0), 0x0000_00E7);
        assert_eq!(set_clear_color(0.0, 0.0, 0.0, 2.0), 0xFE00_0000);
        assert_eq!(set_clear_color(2.0, 0.0, 0.0, 0.0), 0x00FE_0000);
    }

    /// The channels read back from the packed dword are the arguments' own, in red, green, blue, alpha order, each
    /// truncated to 255ths.
    #[test]
    fn the_clear_channels_read_back_in_the_arguments_order() {
        let argb = set_clear_color(0.5, 0.25, 1.0, 0.705);
        assert_eq!(
            clear_color_channels(argb),
            [127.0 / 255.0, 63.0 / 255.0, 1.0, 179.0 / 255.0]
        );
    }

    /// 0x004F88F8: FlipbookCoord (0xF) is the render context's +0xE0.
    #[test]
    fn flipbook_coord_provides_the_render_contexts_frame() {
        assert_eq!(
            provide_float_parameter(USAGE_FLIPBOOK_COORD),
            Some(FloatParameter::FlipbookCoord)
        );
        assert_eq!(USAGE_FLIPBOOK_COORD, 0xF);
    }

    /// 0x004F8904-0x004F890F: 0x13 is the current shader parameter's float resource.
    #[test]
    fn usage_0x13_provides_the_frame_effects_float() {
        assert_eq!(
            provide_float_parameter(USAGE_FRAME_EFFECT_FLOAT),
            Some(FloatParameter::FrameEffectFloat)
        );
        assert_eq!(USAGE_FRAME_EFFECT_FLOAT, 0x13);
    }

    /// 0x004F88DA: ApplicationTime (0x29) is the application's time.
    #[test]
    fn application_time_provides_the_application_time() {
        assert_eq!(
            provide_float_parameter(USAGE_APPLICATION_TIME),
            Some(FloatParameter::Runtime(Runtime::ApplicationTime))
        );
        assert_eq!(USAGE_APPLICATION_TIME, 0x29);
    }

    /// 0x004F88E5: FocalPlane (0x2A) is g_sceneFocalPlane, the same value as the `scene_focalplane` runtime resource.
    #[test]
    fn focal_plane_provides_the_scenes_focal_plane() {
        assert_eq!(
            provide_float_parameter(USAGE_FOCAL_PLANE),
            Some(FloatParameter::Runtime(Runtime::FocalPlane))
        );
        assert_eq!(runtime_of("scene_focalplane"), Some(Runtime::FocalPlane));
        assert_eq!(USAGE_FOCAL_PLANE, 0x2A);
    }

    /// 0x004F88ED: FrameTime (0x2B) is `g_graphics+0x3C`, the frame's seconds, not the application time.
    #[test]
    fn frame_time_provides_the_frames_seconds() {
        assert_eq!(
            provide_float_parameter(USAGE_FRAME_TIME),
            Some(FloatParameter::Runtime(Runtime::FrameTime))
        );
        assert_ne!(
            provide_float_parameter(USAGE_FRAME_TIME),
            provide_float_parameter(USAGE_APPLICATION_TIME)
        );
        assert_eq!(USAGE_FRAME_TIME, 0x2B);
    }

    /// 0x004F88C7 / 0x004F8932: every other usage provides nothing, those beside the cases too.
    #[test]
    fn any_other_usage_provides_nothing() {
        let provided = [0xF, 0x13, 0x29, 0x2A, 0x2B];
        for usage in -1..0x40 {
            if !provided.contains(&usage) {
                assert_eq!(provide_float_parameter(usage), None, "{usage:#x}");
            }
        }
        assert_eq!(provide_float_parameter(i32::MIN), None);
        assert_eq!(provide_float_parameter(i32::MAX), None);
    }

    /// SetUsage 0x00509870's words: a parameter named for a provided engine usage gets its value; FlipbookCoord's and the
    /// other usages' words get none of the frame effects' engine values.
    #[test]
    fn a_usage_word_gives_its_engine_value() {
        assert_eq!(engine_value("ApplicationTime"), Some(Runtime::ApplicationTime));
        assert_eq!(engine_value("FocalPlane"), Some(Runtime::FocalPlane));
        assert_eq!(engine_value("FrameTime"), Some(Runtime::FrameTime));
        // EqualsNoCase (0x00509ACB, 0x00509B03, 0x00509B1F): the word's case does not matter.
        assert_eq!(engine_value("applicationtime"), Some(Runtime::ApplicationTime));
        assert_eq!(engine_value("FOCALPLANE"), Some(Runtime::FocalPlane));
        assert_eq!(engine_value("frameTime"), Some(Runtime::FrameTime));
        assert_eq!(engine_value("Frame Time"), None);
        assert_eq!(engine_value(""), None);
        assert_eq!(engine_value("FlipbookCoord"), None);
        assert_eq!(engine_value("ExternalColor"), None);
        assert_eq!(engine_value("fFocalPlane"), None);
        assert_eq!(engine_value("fBlurWidth"), None);
    }

    fn target(attributes: &[(&str, &str)]) -> RenderTarget {
        let owned: Vec<(String, String)> = attributes.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        RenderTarget::from_attributes(&owned)
    }

    /// The constructor 0x00458620, its InitFields 0x0045DD80 and ReadBackBufferSize 0x0045D9D0: back buffer size, format
    /// 3, no flags, depth format 0x1B, clear the origin (0, 0, 0, 1).
    #[test]
    fn a_target_with_no_attributes_keeps_the_constructors_state() {
        let t = target(&[]);
        assert_eq!(parse_size(&t.width, 800, 600), 800);
        assert_eq!(parse_size(&t.height, 800, 600), 600);
        assert_eq!(t.format, FORMAT_DEFAULT);
        assert_eq!(t.flags, 0);
        assert_eq!(t.depth_format, DEPTH_FORMAT_DEFAULT);
        assert_eq!(t.clear, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(t, RenderTarget::default());
    }

    /// SetAttribute 0x0045DBF0 sets the size anew for each width and height, so the last decides.
    #[test]
    fn the_last_width_and_height_decide() {
        let t = target(&[("width", "256"), ("height", "64"), ("WIDTH", "128"), ("Height", "32")]);
        assert_eq!(t.width, "128");
        assert_eq!(t.height, "32");
    }

    /// SetAttribute 0x0045DBF0's format words, matched without regard to case; any other word is 3.
    #[test]
    fn a_format_word_sets_its_format() {
        let cases = [
            ("a16b16g16r16", 0xB),
            ("A16B16G16R16F", 0x21),
            ("a32b32g32r32f", 0x24),
            ("g16r16", 0x9),
            ("g16r16f", 0x20),
            ("g32r32f", 0x23),
            ("R32F", 0x22),
            ("r8g8b8", 0x2),
            ("l8", 0xC),
            ("a8r8g8b8", FORMAT_DEFAULT),
            ("nonsense", FORMAT_DEFAULT),
        ];
        for (word, format) in cases {
            assert_eq!(target(&[("format", word)]).format, format, "{word}");
        }
        // A later unknown word sets 3 again, it does not keep the earlier one.
        assert_eq!(target(&[("format", "r32f"), ("format", "x")]).format, FORMAT_DEFAULT);
    }

    /// 0x00461695: a format attribute sets flag 0x1 whatever its word.
    #[test]
    fn a_format_attribute_sets_the_format_flag() {
        assert_eq!(target(&[("format", "r32f")]).flags, TARGET_FORMAT);
        assert_eq!(target(&[("Format", "nonsense")]).flags, TARGET_FORMAT);
        assert_eq!(target(&[("format", "")]).flags, TARGET_FORMAT);
    }

    /// 0x004616B6-0x004616D0: d24x8 is 0x1D, any other depth word 0x1C.
    #[test]
    fn a_depth_attribute_sets_the_depth_format() {
        assert_eq!(target(&[("depth", "d24x8")]).depth_format, DEPTH_FORMAT_D24X8);
        assert_eq!(target(&[("depth", "D24X8")]).depth_format, DEPTH_FORMAT_D24X8);
        assert_eq!(target(&[("depth", "d24s8")]).depth_format, DEPTH_FORMAT);
        assert_eq!(target(&[("depth", "backbuffer")]).depth_format, DEPTH_FORMAT);
        assert_eq!(target(&[("depth", "d24x8"), ("depth", "x")]).depth_format, DEPTH_FORMAT);
    }

    /// 0x004616DF / 0x004616E8: backbuffer is the back buffer's depth (0x4), any other word, d24x8 too, a depth of its own (0x2).
    #[test]
    fn a_depth_attribute_sets_its_depth_flag() {
        assert_eq!(target(&[("depth", "BACKBUFFER")]).flags, TARGET_BACKBUFFER_DEPTH);
        assert_eq!(target(&[("depth", "d24x8")]).flags, TARGET_DEPTH);
        assert_eq!(target(&[("depth", "")]).flags, TARGET_DEPTH);
    }

    /// 0x00461703-0x00461719: only the whole word backbuffer_width sets 0x20.
    #[test]
    fn a_back_buffer_width_sets_its_flag() {
        assert_eq!(target(&[("width", "BackBuffer_Width")]).flags, TARGET_BACKBUFFER_WIDTH);
        assert_eq!(target(&[("width", "backbuffer_width/2")]).flags, 0);
        assert_eq!(target(&[("width", "256")]).flags, 0);
        assert_eq!(target(&[("width", "backbuffer_height")]).flags, 0);
    }

    /// 0x00461734-0x0046174A: only the whole word backbuffer_height sets 0x40.
    #[test]
    fn a_back_buffer_height_sets_its_flag() {
        assert_eq!(
            target(&[("height", "BACKBUFFER_HEIGHT")]).flags,
            TARGET_BACKBUFFER_HEIGHT
        );
        assert_eq!(target(&[("height", "backbuffer_height*2")]).flags, 0);
        assert_eq!(target(&[("height", "backbuffer_width")]).flags, 0);
    }

    /// 0x00461765-0x00461777: shared="true" sets 0x10, any other word nothing.
    #[test]
    fn shared_true_sets_the_shared_flag() {
        assert_eq!(target(&[("shared", "TRUE")]).flags, TARGET_SHARED);
        assert_eq!(target(&[("shared", "false")]).flags, 0);
        assert_eq!(target(&[("shared", "1")]).flags, 0);
        assert_eq!(target(&[("shared", "false")]), RenderTarget::default());
    }

    /// 0x004617B1: autoclear sets 0x80 even when its text reads no number, which leaves the clear as it was.
    #[test]
    fn autoclear_sets_its_flag_even_with_no_number() {
        let t = target(&[("autoclear", "")]);
        assert_eq!(t.flags, TARGET_AUTOCLEAR);
        assert_eq!(t.clear, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(target(&[("autoclear", "none")]).flags, TARGET_AUTOCLEAR);
    }

    /// 0x004617D1-0x0046180C: up to four floats as a stream reads them, white space skipped, signs, points and
    /// exponents taken.
    #[test]
    fn autoclear_reads_four_floats_into_the_clear() {
        assert_eq!(
            target(&[("autoclear", "0.5 0.5 0.5 0.705")]).clear,
            [0.5, 0.5, 0.5, 0.705]
        );
        assert_eq!(
            target(&[("autoclear", " \t-0.25\n+.5 2e1 1.5E-1 ")]).clear,
            [-0.25, 0.5, 20.0, 0.15]
        );
        // A number ends at the first other character, and the next read starts there.
        assert_eq!(target(&[("autoclear", "1.5x 2")]).clear, [1.5, 0.0, 0.0, 1.0]);
    }

    /// 0x004617F0: a failed read leaves its slot and every one after it; no fifth number is read.
    #[test]
    fn autoclear_stops_at_the_first_failed_read() {
        assert_eq!(target(&[("autoclear", "0.25")]).clear, [0.25, 0.0, 0.0, 1.0]);
        assert_eq!(target(&[("autoclear", "0.25 x 0.5 0.5")]).clear, [0.25, 0.0, 0.0, 1.0]);
        // An exponent with no digit fails the read.
        assert_eq!(target(&[("autoclear", "0.25 1e 0.5")]).clear, [0.25, 0.0, 0.0, 1.0]);
        assert_eq!(target(&[("autoclear", ". 0.5")]).clear, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(target(&[("autoclear", "1 2 3 4 5")]).clear, [1.0, 2.0, 3.0, 4.0]);
        // A second autoclear reads over the first, keeping what it does not reach.
        assert_eq!(
            target(&[("autoclear", "1 2 3 4"), ("autoclear", "9")]).clear,
            [9.0, 2.0, 3.0, 4.0]
        );
    }

    /// _wcsicmp 0x008E687B: names and words are matched without regard to case.
    #[test]
    fn names_and_words_are_matched_without_regard_to_case() {
        let t = target(&[("DEPTH", "BackBuffer"), ("Shared", "True"), ("AutoClear", "1 1 1 1")]);
        assert_eq!(t.flags, TARGET_BACKBUFFER_DEPTH | TARGET_SHARED | TARGET_AUTOCLEAR);
        assert_eq!(t.clear, [1.0; 4]);
    }

    /// Each attribute ORs into +0x4C and none clears it.
    #[test]
    fn flags_build_up_across_attributes() {
        let t = target(&[
            ("width", "backbuffer_width"),
            ("height", "backbuffer_height"),
            ("format", "a8r8g8b8"),
            ("depth", "d24x8"),
            ("depth", "backbuffer"),
            ("shared", "true"),
            ("shared", "false"),
            ("width", "256"),
            ("autoclear", "0 0 0 0"),
        ]);
        assert_eq!(
            t.flags,
            TARGET_BACKBUFFER_WIDTH
                | TARGET_BACKBUFFER_HEIGHT
                | TARGET_FORMAT
                | TARGET_DEPTH
                | TARGET_BACKBUFFER_DEPTH
                | TARGET_SHARED
                | TARGET_AUTOCLEAR
        );
        assert_eq!(t.width, "256");
    }

    /// 0x004617AF: any other name changes nothing.
    #[test]
    fn another_attribute_changes_nothing() {
        let t = target(&[
            ("id", "Mask"),
            ("value", "backbuffer_width"),
            ("expose", "true"),
            ("clear", "1 1 1 1"),
        ]);
        assert_eq!(t, RenderTarget::default());
    }

    /// The method is called per attribute on the one target: parsing one at a time is the file's fold.
    #[test]
    fn one_attribute_at_a_time_is_the_files_fold() {
        let mut t = RenderTarget::default();
        t.fb_render_target_resource_parse_attribute("width", "backbuffer_width/2");
        t.fb_render_target_resource_parse_attribute("format", "r32f");
        t.fb_render_target_resource_parse_attribute("autoclear", "0.5");
        assert_eq!(
            t,
            target(&[
                ("width", "backbuffer_width/2"),
                ("format", "r32f"),
                ("autoclear", "0.5")
            ])
        );
        assert_eq!(parse_size(&t.width, 800, 600), 400);
    }

    #[test]
    fn a_files_sizes_as_the_engine_parses_them() {
        assert_eq!(parse_size("BACKBUFFER_WIDTH", 1920, 1080), 1920);
        assert_eq!(parse_size("BACKBUFFER_HEIGHT/2", 1920, 1080), 540);
        assert_eq!(parse_size("BACKBUFFER_WIDTH*2", 1920, 1080), 3840);
        assert_eq!(parse_size("BACKBUFFER_WIDTH/0", 1920, 1080), 1920);
        // `+` and `-` are searched for and dropped; a text under 11 characters is a number.
        assert_eq!(parse_size("BACKBUFFER_WIDTH+5", 1920, 1080), 1920);
        assert_eq!(parse_size("256", 1920, 1080), 256);
        assert_eq!(parse_size("BACKBUFFER", 1920, 1080), 0);
    }

    fn default_of(list: &[(&str, &str)]) -> f32 {
        let list: Vec<_> = list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        float_default(&list)
    }

    /// SetAttribute 0x0045DDE0 matches attribute names by _wcsicmp (0x0045DDEE, 0x0045DF0E).
    #[test]
    fn attribute_names_ignore_case() {
        assert_eq!(default_of(&[("Range", "0 2"), ("VALUE", "9")]), 2.0);
    }

    /// With no range read (both ends 0), a value is stored as given (0x0045DE39 to 0x0045DE85).
    #[test]
    fn no_range_clamps_nothing() {
        assert_eq!(default_of(&[("value", "-7.5")]), -7.5);
        assert_eq!(default_of(&[("value", "1000")]), 1000.0);
    }

    /// A value at or below the low end becomes the low end (0x0045DE45, 0x0045DE4D).
    #[test]
    fn a_value_at_or_below_low_is_low() {
        assert_eq!(default_of(&[("range", "1 3"), ("value", "1")]), 1.0);
        assert_eq!(default_of(&[("range", "1 3"), ("value", "0.5")]), 1.0);
    }

    /// A value at or above the high end becomes the high end; one inside the range is kept (0x0045DE60 to 0x0045DE7D).
    #[test]
    fn a_value_at_or_above_high_is_high_and_inside_is_kept() {
        assert_eq!(default_of(&[("range", "1 3"), ("value", "3")]), 3.0);
        assert_eq!(default_of(&[("range", "1 3"), ("value", "4")]), 3.0);
        assert_eq!(default_of(&[("range", "1 3"), ("value", "2.5")]), 2.5);
    }

    /// Only a range read before the value clamps it; one written after leaves the stored value (0x0045DF5B writes only
    /// the range).
    #[test]
    fn a_range_after_the_value_clamps_nothing() {
        assert_eq!(default_of(&[("value", "9"), ("range", "0 2")]), 9.0);
        assert_eq!(default_of(&[("range", "0 2"), ("value", "9")]), 2.0);
    }

    /// A range no wider than 1e-6 (0x00AE7714) clamps nothing (0x0045DE2E, 0x0045DE39).
    #[test]
    fn a_range_no_wider_than_the_least_clamps_nothing() {
        let low = 2.0f32;
        let high = low + RANGE_LEAST / 2.0;
        let range = format!("{low} {high}");
        assert_eq!(default_of(&[("range", &range), ("value", "9")]), 9.0);
        assert_eq!(default_of(&[("range", "2 2"), ("value", "-9")]), -9.0);
        assert_eq!(default_of(&[("range", "2 2.001"), ("value", "9")]), 2.001);
    }

    /// A range whose width is not a number (both ends overflowing to infinity) clamps nothing: the unordered compare
    /// takes the jump at 0x0045DE39.
    #[test]
    fn an_unordered_range_width_clamps_nothing() {
        assert_eq!(default_of(&[("range", "1e40 1e40"), ("value", "5")]), 5.0);
    }

    /// `value` is read as __wtof 0x008E19CD reads it: white space skipped, the leading number, 0 where none starts.
    #[test]
    fn a_value_is_read_as_wtof_reads_it() {
        assert_eq!(default_of(&[("value", "  1.5f")]), 1.5);
        assert_eq!(default_of(&[("value", "\t-2e1x")]), -20.0);
        assert_eq!(default_of(&[("value", "3e")]), 3.0);
        assert_eq!(default_of(&[("value", ".5")]), 0.5);
        assert_eq!(default_of(&[("value", "abc")]), 0.0);
        assert_eq!(default_of(&[("value", "")]), 0.0);
    }

    /// In a `value`, `d` and `D` mark an exponent as `e` does: __wtof (0x0045DE03) is the C runtime's string to double.
    #[test]
    fn a_value_takes_a_d_exponent() {
        assert_eq!(default_of(&[("value", "2d1")]), 20.0);
        assert_eq!(default_of(&[("value", "5D-1")]), 0.5);
        assert_eq!(default_of(&[("value", "2d")]), 2.0);
    }

    /// __wtof's double is stored as a float (FSTP float at 0x0045DE08).
    #[test]
    fn a_value_is_a_double_made_a_float() {
        assert_eq!(default_of(&[("value", "0.1")]), 0.1f64 as f32);
        assert_eq!(default_of(&[("value", "1e300")]), f32::INFINITY);
    }

    /// `range` is read by swscanf "%f %f" (0x0045DF61): an unreadable first number leaves both ends, and a missing or
    /// unreadable second sets only the low end.
    #[test]
    fn a_range_is_read_as_swscanf_reads_it() {
        // Both ends kept: 1 3 still clamps.
        assert_eq!(default_of(&[("range", "1 3"), ("range", "x 0"), ("value", "9")]), 3.0);
        // Only the low end set: 0 and 3.
        assert_eq!(default_of(&[("range", "1 3"), ("range", "0"), ("value", "-1")]), 0.0);
        assert_eq!(default_of(&[("range", "1 3"), ("range", "0 x"), ("value", "9")]), 3.0);
    }

    /// Each %f of a `range` reads on from where the last stopped, needing no blank between, and an `e` with no digits
    /// after it is taken from the text and adds nothing to the number (swscanf 0x008E6A43, called at 0x0045DF61).
    #[test]
    fn a_range_reads_on_from_each_number() {
        // "1-2" is 1 and -2: a value of 0 is at or below 1.
        assert_eq!(default_of(&[("range", "1-2"), ("value", "0")]), 1.0);
        assert_eq!(default_of(&[("range", "1-2"), ("value", "5")]), -2.0);
        // "2e 3" is 2 and 3.
        assert_eq!(default_of(&[("range", "2e 3"), ("value", "9")]), 3.0);
        assert_eq!(default_of(&[("range", "2e 3"), ("value", "0")]), 2.0);
        // An exponent with its digits is the number's.
        assert_eq!(default_of(&[("range", "1e1 2e1"), ("value", "50")]), 20.0);
        // A `d` is no exponent to %f: the second number fails on it, and the high end stays.
        assert_eq!(
            default_of(&[("range", "1 4"), ("range", "2d1 9"), ("value", "50")]),
            4.0
        );
    }

    /// A later range replaces an earlier one, and a later value an earlier one, clamped to the range then.
    #[test]
    fn later_attributes_replace_earlier_ones() {
        assert_eq!(default_of(&[("range", "0 2"), ("range", "0 5"), ("value", "4")]), 4.0);
        assert_eq!(default_of(&[("range", "0 2"), ("value", "1"), ("value", "9")]), 2.0);
        assert_eq!(
            default_of(&[("range", "0 2"), ("value", "9"), ("range", "0 5"), ("value", "4")]),
            4.0
        );
    }

    /// `expose`, `animatable` and any other attribute change no value (0x0045DED6, 0x0045DF34, 0x0045DF69).
    #[test]
    fn other_attributes_change_no_value() {
        assert_eq!(
            default_of(&[
                ("range", "0 2"),
                ("value", "1.5"),
                ("expose", "slider"),
                ("animatable", "true"),
                ("other", "7"),
            ]),
            1.5
        );
        // Nor the range: the value read after them is still clamped to 0..2.
        assert_eq!(
            default_of(&[
                ("range", "0 2"),
                ("expose", "5 6"),
                ("animatable", "5 6"),
                ("slider", "5 6"),
                ("value", "9"),
            ]),
            2.0
        );
    }

    fn runtime_from(list: &[(&str, &str)]) -> Option<Runtime> {
        let list: Vec<_> = list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        fb_eclipse_resource_set_attribute(&list)
    }

    /// The four words pick kinds 0 to 3 (0x0045DFA7, 0x0045DFBC, 0x0045DFD5, 0x0045DFEE).
    #[test]
    fn the_four_words_pick_their_runtime_values() {
        assert_eq!(
            runtime_from(&[("value", "backbuffer_width")]),
            Some(Runtime::BackBufferWidth)
        );
        assert_eq!(
            runtime_from(&[("value", "backbuffer_height")]),
            Some(Runtime::BackBufferHeight)
        );
        assert_eq!(runtime_from(&[("value", "effect_time")]), Some(Runtime::EffectTime));
        assert_eq!(
            runtime_from(&[("value", "scene_focalplane")]),
            Some(Runtime::FocalPlane)
        );
    }

    /// The word is matched by _wcsicmp 0x008E687B, without regard to case.
    #[test]
    fn the_runtime_word_ignores_case() {
        assert_eq!(
            runtime_from(&[("value", "BackBuffer_Width")]),
            Some(Runtime::BackBufferWidth)
        );
        assert_eq!(
            runtime_from(&[("value", "SCENE_FOCALPLANE")]),
            Some(Runtime::FocalPlane)
        );
    }

    /// The attribute's name is matched without regard to case (0x0045DF7E).
    #[test]
    fn the_runtime_attribute_name_ignores_case() {
        assert_eq!(runtime_from(&[("VALUE", "effect_time")]), Some(Runtime::EffectTime));
        assert_eq!(
            runtime_from(&[("Value", "backbuffer_height")]),
            Some(Runtime::BackBufferHeight)
        );
    }

    /// Any other word leaves no runtime value (kind 4, 0x0045DF94).
    #[test]
    fn an_unknown_runtime_word_is_none() {
        assert_eq!(runtime_from(&[("value", "application_time")]), None);
        assert_eq!(runtime_from(&[("value", "")]), None);
        assert_eq!(runtime_from(&[("value", " effect_time")]), None);
        assert_eq!(runtime_from(&[]), None);
    }

    /// Each `value` resets the kind to none before matching (0x0045DF94), so the last one decides.
    #[test]
    fn the_last_runtime_value_decides() {
        assert_eq!(runtime_from(&[("value", "effect_time"), ("value", "foo")]), None);
        assert_eq!(
            runtime_from(&[("value", "effect_time"), ("value", "backbuffer_width")]),
            Some(Runtime::BackBufferWidth)
        );
        assert_eq!(
            runtime_from(&[("value", "foo"), ("value", "effect_time")]),
            Some(Runtime::EffectTime)
        );
    }

    /// `expose`, `range` and others leave the runtime value (0x0045E004 to 0x0045E06D).
    #[test]
    fn other_runtime_attributes_change_no_value() {
        assert_eq!(
            runtime_from(&[
                ("value", "effect_time"),
                ("expose", "true"),
                ("range", "0 1"),
                ("other", "backbuffer_width"),
            ]),
            Some(Runtime::EffectTime)
        );
        assert_eq!(runtime_from(&[("range", "0 1"), ("expose", "false")]), None);
    }
}
