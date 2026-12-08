use super::super::number;

/// A float attribute reads as the engine's `stringstream << float` writes it (String::FromFloat 0x00458520), as
/// `Attribute<float>::GetTextInto` (0x005E60E0) and `Attribute<float, CustomStorage>::GetTextInto` (0x0073B340)
/// write it: six significant digits, no padding or trailing zeros, whole numbers bare, plain from 1e-4 up to 1e6,
/// and outside that an exponent of a sign and three digits (`__cftoe2_l` 0x008EEA64). The six-digit rounding
/// decides the style (999999.7 rounds to 1.00000e6, so it takes the exponent). Zero is "0" and negative zero keeps
/// its sign.
#[test]
fn a_float_attribute_reads_as_the_engines_stream_writes_it() {
    for (value, text) in [
        (0.0, "0"),
        (-0.0, "-0"),
        (100.0, "100"),
        (-2.5, "-2.5"),
        (33.333332, "33.3333"),
        (0.1, "0.1"),
        (123456.0, "123456"),
        (0.0001, "0.0001"),
        (1_000_000.0, "1e+006"),
        (0.00001, "1e-005"),
        (1_234_567.0, "1.23457e+006"),
        (-2.5e-7, "-2.5e-007"),
        (1.0e20, "1e+020"),
        (999_999.7, "1e+006"),
        (0.5, "0.5"),
        (12.0, "12"),
        (-7.25, "-7.25"),
        (123_456.79, "123457"),
        (99_999.95, "100000"),
        (0.000_123_45, "0.00012345"),
        (2_500_000.0, "2.5e+006"),
        (1.5e-5, "1.5e-005"),
        (-3.0e-10, "-3e-010"),
        (3.0, "3"),
        (-0.75, "-0.75"),
        (654_321.0, "654321"),
        (0.0002, "0.0002"),
        (7_000_000.0, "7e+006"),
        (2.0e-6, "2e-006"),
        (-4.5e12, "-4.5e+012"),
    ] {
        assert_eq!(number(value), text, "{value:e}");
    }
}

/// 0x005E60E0, 0x0073B340 (after Get 0x007359F0) and `GetText` 0x0073B370 store the getter's value as a float (FSTP
/// float at 0x005E60E7, 0x0073B347, 0x0073B3CD) before FromFloat formats it, so the text is the six-digit rounding
/// of the f32, not of a wider value.
#[test]
fn get_text_formats_the_value_as_an_f32() {
    for (value, text) in [
        (0.1, "0.1"),
        (0.3, "0.3"),
        (1.0 / 3.0, "0.333333"),
        (16_777_217.0, "1.67772e+007"),
        (2.0 / 3.0, "0.666667"),
        (0.7, "0.7"),
        (1.1, "1.1"),
        (100_000_001.0, "1e+008"),
        (1.0 / 7.0, "0.142857"),
        (0.9, "0.9"),
        (2.2, "2.2"),
        (33_554_433.0, "3.35544e+007"),
    ] {
        assert_eq!(number(value), text, "{value:e}");
    }
}

/// A non-finite float is written as the CRT writes it (0x009071FF), by 0x005E60E0, 0x0073B340 and 0x0073B370:
/// `1.#INF` with its sign, `1.#QNAN`, `1.#SNAN` with their signs, and `-1.#IND` for the sign-set default NaN alone.
#[test]
fn get_text_writes_the_crt_text_for_a_non_finite_value() {
    assert_eq!(number(f32::INFINITY), "1.#INF");
    assert_eq!(number(f32::NEG_INFINITY), "-1.#INF");
    for (bits, text) in [
        (0xFFC0_0000, "-1.#IND"),
        (0x7FC0_0000, "1.#QNAN"),
        (0xFFC0_0001, "-1.#QNAN"),
        (0x7FC0_0001, "1.#QNAN"),
        (0xFFC0_0002, "-1.#QNAN"),
        (0x7F80_0001, "1.#SNAN"),
        (0x7F80_0002, "1.#SNAN"),
        (0xFF80_0001, "-1.#SNAN"),
    ] {
        assert_eq!(number(f32::from_bits(bits)), text, "{bits:#010x}");
    }
}

/// `Attribute<float>::GetText` (0x005E6110) and `Attribute<float, CustomStorage>::GetText` (0x0073B370) build their
/// string empty (0x005E6151, 0x0073B3B1) before FromFloat fills it, so the text is the number alone, and asking
/// again gives the same text, never the old text with more appended.
#[test]
fn get_text_returns_only_the_floats_text() {
    for (value, text) in [
        (100.0, "100"),
        (-2.5, "-2.5"),
        (1.0, "1"),
        (4.5, "4.5"),
        (-12.0, "-12"),
        (0.25, "0.25"),
    ] {
        assert_eq!(number(value), text, "{value}");
        assert_eq!(number(value), text, "{value}, asked again");
    }
}
