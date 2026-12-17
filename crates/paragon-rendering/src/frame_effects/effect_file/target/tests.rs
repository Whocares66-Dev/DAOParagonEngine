use super::*;

/// SetClearColor 0x00868490 truncates each channel after scaling by 255, keeps the low byte
/// and packs alpha, red, green and blue into the driver's clear colour.
#[test]
fn clear_color_truncates_and_wraps_each_argb_byte() {
    for ([r, g, b, a], packed) in [
        ([0.0, 0.0, 0.0, 0.0], 0),
        ([0.0, 0.0, 0.5, 0.0], 127),
        ([0.0, 0.0, 0.705, 0.0], 179),
        ([0.0, 0.0, 0.999, 0.0], 254),
        ([1.0, 0.0, 0.0, 0.0], 0x00FF_0000),
        ([0.0, 1.0, 0.0, 0.0], 0x0000_FF00),
        ([0.0, 0.0, 1.0, 0.0], 0x0000_00FF),
        ([0.0, 0.0, 0.0, 1.0], 0xFF00_0000),
        ([0.5, 0.5, 0.5, 0.705], 0xB37F_7F7F),
        ([0.0, 2.0, 0.0, 0.0], 0x0000_FE00),
        ([0.0, 0.0, -0.1, 0.0], 0x0000_00E7),
        ([0.0, 0.0, 0.0, 2.0], 0xFE00_0000),
        ([2.0, 0.0, 0.0, 0.0], 0x00FE_0000),
    ] {
        assert_eq!(set_clear_color(r, g, b, a), packed, "{r} {g} {b} {a}");
    }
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

/// A file's attributes as the reader hands them over.
fn owned(attributes: &[(&str, &str)]) -> Vec<(String, String)> {
    attributes.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
}

fn target(attributes: &[(&str, &str)]) -> RenderTarget {
    RenderTarget::from_attributes(&owned(attributes))
}

/// The constructor 0x00458620, its InitFields 0x0045DD80 and ReadBackBufferSize 0x0045D9D0: back buffer size,
/// format 3, no flags, depth format 0x1B, clear the origin (0, 0, 0, 1).
#[test]
fn a_target_with_no_attributes_keeps_the_constructors_state() {
    let t = target(&[]);
    assert_eq!(parse_size(&t.width, 800, 600), 800);
    assert_eq!(parse_size(&t.height, 800, 600), 600);
    assert_eq!(t.format, 3);
    assert_eq!(t.flags, 0);
    assert_eq!(t.depth_format, 0x1B);
    assert_eq!(t.clear, [0.0, 0.0, 0.0, 1.0]);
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
        ("a8r8g8b8", 3),
        ("nonsense", 3),
    ];
    for (word, format) in cases {
        assert_eq!(target(&[("format", word)]).format, format, "{word}");
    }
    // A later unknown word sets 3 again, it does not keep the earlier one.
    assert_eq!(target(&[("format", "r32f"), ("format", "x")]).format, 3);
}

/// 0x004616B6-0x004616D0: d24x8 is 0x1D, any other depth word 0x1C.
#[test]
fn a_depth_attribute_sets_the_depth_format() {
    let rows: [(&[(&str, &str)], u32); 5] = [
        (&[("depth", "d24x8")], 0x1D),
        (&[("depth", "D24X8")], 0x1D),
        (&[("depth", "d24s8")], 0x1C),
        (&[("depth", "backbuffer")], 0x1C),
        (&[("depth", "d24x8"), ("depth", "x")], 0x1C),
    ];
    for (attributes, format) in rows {
        assert_eq!(target(attributes).depth_format, format, "{attributes:?}");
    }
}

/// ParseAttribute 0x00461640's flags, a row a target's attributes and the flags (+0x4C) they leave.
#[test]
fn each_attribute_sets_its_flag() {
    let rows: [(&[(&str, &str)], u32); 16] = [
        // 0x00461695: a format attribute sets flag 0x1 whatever its word.
        (&[("format", "r32f")], 0x1),
        (&[("Format", "nonsense")], 0x1),
        (&[("format", "")], 0x1),
        // 0x004616DF / 0x004616E8: backbuffer is the back buffer's depth (0x4), any other word, d24x8 too, a depth
        // of its own (0x2).
        (&[("depth", "BACKBUFFER")], 0x4),
        (&[("depth", "d24x8")], 0x2),
        (&[("depth", "")], 0x2),
        // 0x00461703-0x00461719: only the whole word backbuffer_width sets 0x20.
        (&[("width", "BackBuffer_Width")], 0x20),
        (&[("width", "backbuffer_width/2")], 0),
        (&[("width", "256")], 0),
        (&[("width", "backbuffer_height")], 0),
        // 0x00461734-0x0046174A: only the whole word backbuffer_height sets 0x40.
        (&[("height", "BACKBUFFER_HEIGHT")], 0x40),
        (&[("height", "backbuffer_height*2")], 0),
        (&[("height", "backbuffer_width")], 0),
        // 0x00461765-0x00461777: shared="true" sets 0x10, any other word nothing.
        (&[("shared", "TRUE")], 0x10),
        (&[("shared", "false")], 0),
        (&[("shared", "1")], 0),
    ];
    for (attributes, flags) in rows {
        assert_eq!(target(attributes).flags, flags, "{attributes:?}");
    }
}

/// The autoclear colour a target's attributes leave, a row each.
#[test]
fn autoclear_reads_the_clear() {
    let rows: [(&[(&str, &str)], [f32; 4]); 11] = [
        // 0x004617B1 sets the flag even when the stream contains no number.
        (&[("autoclear", "")], [0.0, 0.0, 0.0, 1.0]),
        (&[("autoclear", "none")], [0.0, 0.0, 0.0, 1.0]),
        // 0x004617D1-0x0046180C: up to four floats as a stream reads them, white space skipped, signs, points and
        // exponents taken.
        (&[("autoclear", "0.5 0.5 0.5 0.705")], [0.5, 0.5, 0.5, 0.705]),
        (&[("autoclear", " \t-0.25\n+.5 2e1 1.5E-1 ")], [-0.25, 0.5, 20.0, 0.15]),
        // A number ends at the first other character, and the next read starts there.
        (&[("autoclear", "1.5x 2")], [1.5, 0.0, 0.0, 1.0]),
        // 0x004617F0: a failed read leaves its slot and every one after it; no fifth number is read.
        (&[("autoclear", "0.25")], [0.25, 0.0, 0.0, 1.0]),
        (&[("autoclear", "0.25 x 0.5 0.5")], [0.25, 0.0, 0.0, 1.0]),
        // An exponent with no digit fails the read.
        (&[("autoclear", "0.25 1e 0.5")], [0.25, 0.0, 0.0, 1.0]),
        (&[("autoclear", ". 0.5")], [0.0, 0.0, 0.0, 1.0]),
        (&[("autoclear", "1 2 3 4 5")], [1.0, 2.0, 3.0, 4.0]),
        // A second autoclear reads over the first, keeping what it does not reach.
        (&[("autoclear", "1 2 3 4"), ("autoclear", "9")], [9.0, 2.0, 3.0, 4.0]),
    ];
    for (attributes, clear) in rows {
        let target = target(attributes);
        assert_eq!(target.flags, 0x80, "{attributes:?}");
        assert_eq!(target.clear, clear, "{attributes:?}");
    }
}

/// _wcsicmp 0x008E687B: names and words are matched without regard to case.
#[test]
fn names_and_words_are_matched_without_regard_to_case() {
    let t = target(&[("DEPTH", "BackBuffer"), ("Shared", "True"), ("AutoClear", "1 1 1 1")]);
    assert_eq!(t.flags, 0x94);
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
    assert_eq!(t.flags, 0xF7);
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

/// IFBGenericSurfaceResource::ParseSize 0x0045DA20.
#[test]
fn a_files_sizes_as_the_engine_parses_them() {
    assert_eq!(parse_size("backbuffer_width/2", 800, 600), 400);
    assert_eq!(parse_size("BACKBUFFER_WIDTH", 1920, 1080), 1920);
    assert_eq!(parse_size("BACKBUFFER_HEIGHT/2", 1920, 1080), 540);
    assert_eq!(parse_size("BACKBUFFER_WIDTH*2", 1920, 1080), 3840);
    assert_eq!(parse_size("BACKBUFFER_WIDTH/0", 1920, 1080), 1920);
    // `+` and `-` are searched for and dropped; a text under 11 characters is a number.
    assert_eq!(parse_size("BACKBUFFER_WIDTH+5", 1920, 1080), 1920);
    assert_eq!(parse_size("256", 1920, 1080), 256);
    assert_eq!(parse_size("BACKBUFFER", 1920, 1080), 0);
}
