//! Render target resource attributes, size parsing, and clear colour packing
//! (`FBRenderTargetResource::ParseAttribute` 0x00461640, `ParseSize` 0x0045DA20, `SetClearColor` 0x00868490).

/// A target's width or height as the file writes it (ParseSize 0x0045DA20): under 11 characters a plain number; else a
/// first token of `backbuffer_width` or `backbuffer_height` (anything else is 0) with one `*n` or `/n`, truncating,
/// `/0` the base; `+` and `-` are ignored.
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

/// `D3DDriver::D3DGraphicsDriver::SetClearColor` (0x00868490, driver slot 12): the ARGB dword `Clear` uses (+0x104)
/// from a colour's four floats. Each is multiplied by 255 (the double at 0x00AF6EA8) under the caller's control word
/// (each FMUL comes before the FLDCW that sets the truncation), then stored with the rounding set to truncate (0xC00),
/// toward zero; its low byte is the channel: red in bits 16 to 23, green 8 to 15, blue 0 to 7, alpha 24 to 31. So 0.5
/// is 127 and 0.705 is 179.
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
    /// regard to case. The surface's own first ([`Self::ifb_generic_surface_resource_set_attribute`]), then: `format`
    /// sets [`TARGET_FORMAT`]; `depth` sets the depth format ([`DEPTH_FORMAT_D24X8`] for `d24x8`, else
    /// [`DEPTH_FORMAT`]) and [`TARGET_BACKBUFFER_DEPTH`] for `backbuffer`, else [`TARGET_DEPTH`]; `width` of
    /// `backbuffer_width` and `height` of `backbuffer_height` set their flags; `shared` of `true` sets
    /// [`TARGET_SHARED`]; `autoclear` sets [`TARGET_AUTOCLEAR`] and reads up to four numbers into the clear colour by a
    /// wide stream's `>> float` (0x00454300), the first that fails leaving it and those after it as they were. Left:
    /// `properties` (ApplyProperties 0x0045EC30), which copies a registered shared target's size and format at parse,
    /// where Paragon's targets are registered as they are drawn (frame_draw.rs).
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
            self.width.clear();
            self.width.push_str(value);
        } else if name.eq_ignore_ascii_case("height") {
            self.height.clear();
            self.height.push_str(value);
        } else if name.eq_ignore_ascii_case("format") {
            self.format = FORMATS
                .iter()
                .find(|(word, _)| value.eq_ignore_ascii_case(word))
                .map_or(FORMAT_DEFAULT, |&(_, format)| format);
        }
    }
}

/// The next float a wide string stream reads, `basic_istream<wchar_t>::operator>>(float&)` 0x00454300 (the MSVC
/// `num_get`): C white space skipped, then a sign, digits, a point and digits, and an exponent with its sign and
/// digits; no digit before the exponent, or an exponent with none, fails, and the stream reads nothing after a failure.
/// `rest` is left after the number.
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

#[cfg(test)]
mod tests;
