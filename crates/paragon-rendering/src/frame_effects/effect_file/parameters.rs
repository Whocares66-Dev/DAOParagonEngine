//! Engine runtime values, material float usages, and float resource attribute parsing
//! (`FBEclipseResource::SetAttribute` 0x0045DF70, `Graphics::ProvideFloatParameter` 0x004F88C0,
//! `FBFloat32Resource::SetAttribute` 0x0045DDE0).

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

/// A runtime resource's value by the file's word (0x0045DF70).
pub fn runtime_of(value: &str) -> Option<Runtime> {
    if value.eq_ignore_ascii_case("backbuffer_width") {
        Some(Runtime::BackBufferWidth)
    } else if value.eq_ignore_ascii_case("backbuffer_height") {
        Some(Runtime::BackBufferHeight)
    } else if value.eq_ignore_ascii_case("effect_time") {
        Some(Runtime::EffectTime)
    } else if value.eq_ignore_ascii_case("scene_focalplane") {
        Some(Runtime::FocalPlane)
    } else {
        None
    }
}

/// A runtime resource's value as its file's attributes set it (FBEclipseResource::SetAttribute 0x0045DF70): each
/// `value` attribute (name matched without regard to case) sets it anew, to its word's runtime value or to none (4,
/// 0x0045DF94), so the last one decides. `expose` and `range` set the editor's flag and a range nothing reads, and
/// change no value. The method is the runtime resource's own (it writes its own +0x2C), so compile asks it of a
/// `<runtime>` resource only: a target's attributes go to FBRenderTargetResource::ParseAttribute 0x00461640, which has
/// no such words. Left: the dirty byte +0x28 (0x0045DFFC), since a runtime source is read fresh each frame; `expose`'s
/// +0x29 and +0x8 (0x0045E02D) and `range`'s +0x34/+0x38 (0x0045E065), which nothing in Paragon reads.
pub fn fb_eclipse_resource_set_attribute(attributes: &[(String, String)]) -> Option<Runtime> {
    attributes
        .iter()
        .rfind(|(name, _)| name.eq_ignore_ascii_case("value"))
        .and_then(|(_, value)| runtime_of(value))
}

/// A float usage's id as MaterialInternalParamTemp::SetUsage 0x00509870 gives it: `FlipbookCoord`.
pub const USAGE_FLIPBOOK_COORD: i32 = 0xF;
/// The usage whose value is the render context's current shader parameter (+0x144), a frame effect's float resource
/// (Graphics::ProvideFloatParameter 0x004F88C0, which reads it by FBFloat32Resource::GetValue 0x0045EDB0). No
/// instruction holds the id: the switch indexes its case bytes at 0x004F8950 by the usage less FlipbookCoord's 0xF
/// (0x004F88C4), and entry 4 of them leads to the case at 0x004F8904 (the decompile's `case 0x13`, read from that
/// table).
pub const USAGE_FRAME_EFFECT_FLOAT: i32 = USAGE_FLIPBOOK_COORD + 4;
/// `ApplicationTime`'s usage (SetUsage 0x00509870).
pub const USAGE_APPLICATION_TIME: i32 = 0x29;
/// `FocalPlane`'s usage (SetUsage 0x00509870).
pub const USAGE_FOCAL_PLANE: i32 = 0x2A;
/// `FrameTime`'s usage (SetUsage 0x00509870).
pub const USAGE_FRAME_TIME: i32 = 0x2B;

/// Where a float parameter's value comes from by its usage (Graphics::ProvideFloatParameter 0x004F88C0): FlipbookCoord
/// the render context's +0xE0, a frame effect's float the resource its line set (FBFloat32Resource::GetValue
/// 0x0045EDB0), ApplicationTime the double at `g_graphics+0x40` made a float, FocalPlane g_sceneFocalPlane 0x00BF2200,
/// FrameTime `g_graphics+0x3C`; any other usage provides nothing (0x004F8932), and the caller sets the parameter
/// another way.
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

/// The width a float resource's range must pass for its `value` to be clamped to it (0x00AE7714, compared at
/// 0x0045DE2E).
pub const RANGE_LEAST: f32 = 1e-6;

/// One `%f` of the C runtime's `swscanf` (0x008E6A43, as SetAttribute 0x0045DDE0 reads a range at 0x0045DF61): C white
/// space skipped, then a sign and digits with at most one point, and None where no digit is. An `e` or `E` after them
/// is taken from the text with its sign and whatever digits follow, and with no digits it adds nothing to the number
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
/// its number is missing and the second unread when the first is; `value` by `__wtof` 0x008E19CD (the C runtime's
/// string to double, [`paragon_math::parse::wcstod_f32`]: 0 where no number starts, an `e`, `E`, `d` or `D`
/// exponent, a double made a float), clamped to the range as it stands then unless that is no wider than 1e-6 (or not a
/// number). A range written after its value, as every shipped file does, clamps nothing. Left: the dirty byte +0x28
/// (0x0045DE49), which has the exe upload the value again, where Paragon's instances hold their floats themselves; and
/// `expose` (+0x29 and +0x8, 0x0045DED6) and `animatable` (+0x2A, 0x0045DF34), the toolset's flags, which change no
/// value and which nothing in Paragon reads.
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
            let value = paragon_math::parse::wcstod_f32(text);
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

#[cfg(test)]
mod tests;
