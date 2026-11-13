//! The frame-buffer effects' files as the engine parses them (#392, moved from the app's render/frame.rs, which holds the
//! effects' instances and draws them): a target's size, a runtime resource's value, a float resource's default and the
//! effects' sort by layer.

/// What an engine's value (`runtime`) comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    BackBufferWidth,
    BackBufferHeight,
    EffectTime,
    FocalPlane,
    ApplicationTime,
    CameraNear,
}

/// The game's sort of a list by layer (FrameBufferEffects::Sort 0x00457250: MSVC's insertion sort at 32 or fewer, 0x00456900): an element not greater than the
/// first goes to the front, else back past every element it is not greater than, so ties come out reversed.
pub fn sort_by_layer<T>(list: &mut [T], layer: impl Fn(&T) -> i32) {
    for i in 1..list.len() {
        let x = layer(&list[i]);
        if x <= layer(&list[0]) {
            list[..=i].rotate_right(1);
        } else {
            let mut j = i;
            while x <= layer(&list[j - 1]) {
                j -= 1;
            }
            list[j..=i].rotate_right(1);
        }
    }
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

/// A value the engine gives a shader itself: ApplicationTime (usage 0x29, 0x004F88C0), and the camera's near plane Paragon's
/// depth buffer needs where the game's second target holds the distance (dof.rs).
pub fn engine_value(name: &str) -> Option<Runtime> {
    match name {
        "ApplicationTime" => Some(Runtime::ApplicationTime),
        "CameraNear" => Some(Runtime::CameraNear),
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
/// to double, [`crate::wcstod_f32`]: 0 where no number starts, an `e`, `E`, `d` or `D` exponent, a double made a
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
            let value = crate::wcstod_f32(text);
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
mod tests {
    use super::*;

    /// Ties come out reversed (0x00456900): the Fade's .arl lists da_bloom, da_hsvmatrix, da_fade and a capture of its frame
    /// draws da_fade first (dev/FRAME_EFFECTS.md, #206).
    #[test]
    fn the_sort_reverses_ties() {
        let mut list = [("da_bloom", 10), ("da_hsvmatrix", 20), ("da_fade", 10)];
        sort_by_layer(&mut list, |e| e.1);
        assert_eq!(list.map(|e| e.0), ["da_fade", "da_bloom", "da_hsvmatrix"]);
        let mut list = [("a", 5), ("b", 1), ("c", 5), ("d", 3), ("e", 1)];
        sort_by_layer(&mut list, |e| e.1);
        assert_eq!(list.map(|e| e.0), ["e", "b", "d", "c", "a"]);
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
