use super::*;

/// A file's attributes as the reader hands them over.
fn owned(attributes: &[(&str, &str)]) -> Vec<(String, String)> {
    attributes.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
}

/// Graphics::ProvideFloatParameter 0x004F88C0, a row a provided usage: its constant's number and what it provides.
#[test]
fn each_usage_provides_its_float() {
    let rows = [
        // 0x004F88F8: FlipbookCoord (0xF) is the render context's +0xE0.
        (USAGE_FLIPBOOK_COORD, 0xF, FloatParameter::FlipbookCoord),
        // 0x004F8904-0x004F890F: 0x13 is the current shader parameter's float resource.
        (USAGE_FRAME_EFFECT_FLOAT, 0x13, FloatParameter::FrameEffectFloat),
        // 0x004F88DA: ApplicationTime (0x29) is the application's time.
        (
            USAGE_APPLICATION_TIME,
            0x29,
            FloatParameter::Runtime(Runtime::ApplicationTime),
        ),
        // 0x004F88E5: FocalPlane (0x2A) is g_sceneFocalPlane, the same value as the `scene_focalplane` runtime
        // resource.
        (USAGE_FOCAL_PLANE, 0x2A, FloatParameter::Runtime(Runtime::FocalPlane)),
        // 0x004F88ED: FrameTime (0x2B) is `g_graphics+0x3C`, the frame's seconds, not the application time.
        (USAGE_FRAME_TIME, 0x2B, FloatParameter::Runtime(Runtime::FrameTime)),
    ];
    for (usage, number, provided) in rows {
        assert_eq!(provide_float_parameter(usage), Some(provided));
        assert_eq!(usage, number);
    }
    assert_eq!(runtime_of("scene_focalplane"), Some(Runtime::FocalPlane));
    assert_ne!(
        provide_float_parameter(USAGE_FRAME_TIME),
        provide_float_parameter(USAGE_APPLICATION_TIME)
    );
}

/// 0x004F88C7 / 0x004F8932: every other usage provides nothing, those beside the cases too.
#[test]
fn any_other_usage_provides_nothing() {
    let provided = [0xF, 0x13, 0x29, 0x2A, 0x2B];
    for usage in (-1..0x40).filter(|u| !provided.contains(u)).chain([i32::MIN, i32::MAX]) {
        assert_eq!(provide_float_parameter(usage), None, "{usage:#x}");
    }
}

/// SetUsage 0x00509870's words: a parameter named for a provided engine usage gets its value; FlipbookCoord's and
/// the other usages' words get none of the frame effects' engine values.
#[test]
fn a_usage_word_gives_its_engine_value() {
    assert_eq!(engine_value("ApplicationTime"), Some(Runtime::ApplicationTime));
    assert_eq!(engine_value("FocalPlane"), Some(Runtime::FocalPlane));
    assert_eq!(engine_value("FrameTime"), Some(Runtime::FrameTime));
    // EqualsNoCase (0x00509ACB, 0x00509B03, 0x00509B1F): the word's case does not matter.
    assert_eq!(engine_value("applicationtime"), Some(Runtime::ApplicationTime));
    assert_eq!(engine_value("FOCALPLANE"), Some(Runtime::FocalPlane));
    assert_eq!(engine_value("frameTime"), Some(Runtime::FrameTime));
    for word in [
        "Frame Time",
        "",
        "FlipbookCoord",
        "ExternalColor",
        "fFocalPlane",
        "fBlurWidth",
    ] {
        assert_eq!(engine_value(word), None, "{word}");
    }
}

/// FBFloat32Resource::SetAttribute 0x0045DDE0, a row a float's attributes and the value they leave.
#[test]
fn a_floats_attributes_give_its_value() {
    let rows: &[(&[(&str, &str)], f32)] = &[
        // SetAttribute 0x0045DDE0 matches attribute names by _wcsicmp (0x0045DDEE, 0x0045DF0E).
        (&[("Range", "0 2"), ("VALUE", "9")], 2.0),
        // With no range read (both ends 0), a value is stored as given (0x0045DE39 to 0x0045DE85).
        (&[("value", "-7.5")], -7.5),
        (&[("value", "1000")], 1000.0),
        // A value at or below the low end becomes the low end (0x0045DE45, 0x0045DE4D).
        (&[("range", "1 3"), ("value", "1")], 1.0),
        (&[("range", "1 3"), ("value", "0.5")], 1.0),
        // A value at or above the high end becomes the high end; one inside the range is kept (0x0045DE60 to
        // 0x0045DE7D).
        (&[("range", "1 3"), ("value", "3")], 3.0),
        (&[("range", "1 3"), ("value", "4")], 3.0),
        (&[("range", "1 3"), ("value", "2.5")], 2.5),
        // Only a range read before the value clamps it; one written after leaves the stored value (0x0045DF5B
        // writes only the range).
        (&[("value", "9"), ("range", "0 2")], 9.0),
        (&[("range", "0 2"), ("value", "9")], 2.0),
        // A range whose width is not a number (both ends overflowing to infinity) clamps nothing: the unordered
        // compare takes the jump at 0x0045DE39.
        (&[("range", "1e40 1e40"), ("value", "5")], 5.0),
        // `value` is read as __wtof 0x008E19CD reads it: white space skipped, the leading number, 0 where none
        // starts.
        (&[("value", "  1.5f")], 1.5),
        (&[("value", "\t-2e1x")], -20.0),
        (&[("value", "3e")], 3.0),
        (&[("value", ".5")], 0.5),
        (&[("value", "abc")], 0.0),
        (&[("value", "")], 0.0),
        // In a `value`, `d` and `D` mark an exponent as `e` does: __wtof (0x0045DE03) is the C runtime's string to
        // double.
        (&[("value", "2d1")], 20.0),
        (&[("value", "5D-1")], 0.5),
        (&[("value", "2d")], 2.0),
        // __wtof's double is stored as a float (FSTP float at 0x0045DE08).
        (&[("value", "0.1")], 0.1f64 as f32),
        (&[("value", "1e300")], f32::INFINITY),
        // `range` is read by swscanf "%f %f" (0x0045DF61): an unreadable first number leaves both ends, and a
        // missing or unreadable second sets only the low end. Both ends kept: 1 3 still clamps.
        (&[("range", "1 3"), ("range", "x 0"), ("value", "9")], 3.0),
        // Only the low end set: 0 and 3.
        (&[("range", "1 3"), ("range", "0"), ("value", "-1")], 0.0),
        (&[("range", "1 3"), ("range", "0 x"), ("value", "9")], 3.0),
        // Each %f of a `range` reads on from where the last stopped, needing no blank between, and an `e` with no
        // digits after it is taken from the text and adds nothing to the number (swscanf 0x008E6A43, called at
        // 0x0045DF61). "1-2" is 1 and -2: a value of 0 is at or below 1.
        (&[("range", "1-2"), ("value", "0")], 1.0),
        (&[("range", "1-2"), ("value", "5")], -2.0),
        // "2e 3" is 2 and 3.
        (&[("range", "2e 3"), ("value", "9")], 3.0),
        (&[("range", "2e 3"), ("value", "0")], 2.0),
        // An exponent with its digits is the number's.
        (&[("range", "1e1 2e1"), ("value", "50")], 20.0),
        // A `d` is no exponent to %f: the second number fails on it, and the high end stays.
        (&[("range", "1 4"), ("range", "2d1 9"), ("value", "50")], 4.0),
        // A later range replaces an earlier one, and a later value an earlier one, clamped to the range then.
        (&[("range", "0 2"), ("range", "0 5"), ("value", "4")], 4.0),
        (&[("range", "0 2"), ("value", "1"), ("value", "9")], 2.0),
        (
            &[("range", "0 2"), ("value", "9"), ("range", "0 5"), ("value", "4")],
            4.0,
        ),
        // `expose`, `animatable` and any other attribute change no value (0x0045DED6, 0x0045DF34, 0x0045DF69).
        (
            &[
                ("range", "0 2"),
                ("value", "1.5"),
                ("expose", "slider"),
                ("animatable", "true"),
                ("other", "7"),
            ],
            1.5,
        ),
        // Nor the range: the value read after them is still clamped to 0..2.
        (
            &[
                ("range", "0 2"),
                ("expose", "5 6"),
                ("animatable", "5 6"),
                ("slider", "5 6"),
                ("value", "9"),
            ],
            2.0,
        ),
    ];
    for &(attributes, value) in rows {
        assert_eq!(float_default(&owned(attributes)), value, "{attributes:?}");
    }
}

/// A range no wider than 1e-6 (0x00AE7714) clamps nothing (0x0045DE2E, 0x0045DE39).
#[test]
fn a_range_no_wider_than_the_least_clamps_nothing() {
    let low = 2.0f32;
    let high = low + RANGE_LEAST / 2.0;
    let range = format!("{low} {high}");
    let default_of = |attributes: &[(&str, &str)]| float_default(&owned(attributes));
    assert_eq!(default_of(&[("range", &range), ("value", "9")]), 9.0);
    assert_eq!(default_of(&[("range", "2 2"), ("value", "-9")]), -9.0);
    assert_eq!(default_of(&[("range", "2 2.001"), ("value", "9")]), 2.001);
}

/// FBEclipseResource::SetAttribute 0x0045DF70, a row a runtime resource's attributes and the value they leave.
#[test]
fn a_runtime_resources_attributes_give_its_value() {
    use Runtime::{BackBufferHeight, BackBufferWidth, EffectTime, FocalPlane};
    let rows: &[(&[(&str, &str)], Option<Runtime>)] = &[
        // The four words pick kinds 0 to 3 (0x0045DFA7, 0x0045DFBC, 0x0045DFD5, 0x0045DFEE).
        (&[("value", "backbuffer_width")], Some(BackBufferWidth)),
        (&[("value", "backbuffer_height")], Some(BackBufferHeight)),
        (&[("value", "effect_time")], Some(EffectTime)),
        (&[("value", "scene_focalplane")], Some(FocalPlane)),
        // The word is matched by _wcsicmp 0x008E687B, without regard to case.
        (&[("value", "BackBuffer_Width")], Some(BackBufferWidth)),
        (&[("value", "SCENE_FOCALPLANE")], Some(FocalPlane)),
        // The attribute's name is matched without regard to case (0x0045DF7E).
        (&[("VALUE", "effect_time")], Some(EffectTime)),
        (&[("Value", "backbuffer_height")], Some(BackBufferHeight)),
        // Any other word leaves no runtime value (kind 4, 0x0045DF94).
        (&[("value", "application_time")], None),
        (&[("value", "")], None),
        (&[("value", " effect_time")], None),
        (&[], None),
        // Each `value` resets the kind to none before matching (0x0045DF94), so the last one decides.
        (&[("value", "effect_time"), ("value", "foo")], None),
        (
            &[("value", "effect_time"), ("value", "backbuffer_width")],
            Some(BackBufferWidth),
        ),
        (&[("value", "foo"), ("value", "effect_time")], Some(EffectTime)),
        // `expose`, `range` and others leave the runtime value (0x0045E004 to 0x0045E06D).
        (
            &[
                ("value", "effect_time"),
                ("expose", "true"),
                ("range", "0 1"),
                ("other", "backbuffer_width"),
            ],
            Some(EffectTime),
        ),
        (&[("range", "0 1"), ("expose", "false")], None),
    ];
    for &(attributes, runtime) in rows {
        assert_eq!(
            fb_eclipse_resource_set_attribute(&owned(attributes)),
            runtime,
            "{attributes:?}"
        );
    }
}
