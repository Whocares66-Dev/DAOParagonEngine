use super::*;

/// SetClearColor 0x00868490 stores each float times 255 with the x87 rounding set to truncate (0xC00): toward
/// zero, not to the nearest.
#[test]
fn a_clear_channel_is_its_float_times_255_truncated() {
    for (blue, byte) in [(0.5, 127), (0.705, 179), (1.0, 255), (0.999, 254), (0.0, 0)] {
        assert_eq!(set_clear_color(0.0, 0.0, blue, 0.0), byte, "{blue}");
    }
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

/// 0x004616B6-0x004616D0: d24x8 is 0x1D, any other depth word 0x1C.
#[test]
fn a_depth_attribute_sets_the_depth_format() {
    let rows: [(&[(&str, &str)], u32); 5] = [
        (&[("depth", "d24x8")], DEPTH_FORMAT_D24X8),
        (&[("depth", "D24X8")], DEPTH_FORMAT_D24X8),
        (&[("depth", "d24s8")], DEPTH_FORMAT),
        (&[("depth", "backbuffer")], DEPTH_FORMAT),
        (&[("depth", "d24x8"), ("depth", "x")], DEPTH_FORMAT),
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
        (&[("format", "r32f")], TARGET_FORMAT),
        (&[("Format", "nonsense")], TARGET_FORMAT),
        (&[("format", "")], TARGET_FORMAT),
        // 0x004616DF / 0x004616E8: backbuffer is the back buffer's depth (0x4), any other word, d24x8 too, a depth
        // of its own (0x2).
        (&[("depth", "BACKBUFFER")], TARGET_BACKBUFFER_DEPTH),
        (&[("depth", "d24x8")], TARGET_DEPTH),
        (&[("depth", "")], TARGET_DEPTH),
        // 0x00461703-0x00461719: only the whole word backbuffer_width sets 0x20.
        (&[("width", "BackBuffer_Width")], TARGET_BACKBUFFER_WIDTH),
        (&[("width", "backbuffer_width/2")], 0),
        (&[("width", "256")], 0),
        (&[("width", "backbuffer_height")], 0),
        // 0x00461734-0x0046174A: only the whole word backbuffer_height sets 0x40.
        (&[("height", "BACKBUFFER_HEIGHT")], TARGET_BACKBUFFER_HEIGHT),
        (&[("height", "backbuffer_height*2")], 0),
        (&[("height", "backbuffer_width")], 0),
        // 0x00461765-0x00461777: shared="true" sets 0x10, any other word nothing.
        (&[("shared", "TRUE")], TARGET_SHARED),
        (&[("shared", "false")], 0),
        (&[("shared", "1")], 0),
    ];
    for (attributes, flags) in rows {
        assert_eq!(target(attributes).flags, flags, "{attributes:?}");
    }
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

/// The autoclear colour a target's attributes leave, a row each.
#[test]
fn autoclear_reads_the_clear() {
    let rows: [(&[(&str, &str)], [f32; 4]); 9] = [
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
        assert_eq!(target(attributes).clear, clear, "{attributes:?}");
    }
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
    let attributes = [
        ("width", "backbuffer_width/2"),
        ("format", "r32f"),
        ("autoclear", "0.5"),
    ];
    let mut t = RenderTarget::default();
    for (name, value) in attributes {
        t.fb_render_target_resource_parse_attribute(name, value);
    }
    assert_eq!(t, target(&attributes));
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
