//! The script command's requirements of the conversions: between ints, floats, strings, objects, resources and vectors
//! (IntToFloat 0x0064F3A0 to ResourceToString 0x00655E90), each pushing its one result in place of the cells it pops,
//! the cells beneath kept ([`pushed`] asserts that of every row). A cell of another type is the dispatch's
//! (`dispatch::a_cell_of_the_wrong_type_ends_the_run`).

use super::*;
use crate::scripting::commands::names::{
    CHAR_TO_INT, FEET_TO_METERS, FLOAT_TO_INT, FLOAT_TO_STRING, GET_STRING_LENGTH, HEX_STRING_TO_INT, INT_TO_CHAR,
    INT_TO_FLOAT, INT_TO_HEX_STRING, INT_TO_STRING, OBJECT_TO_STRING, RESOURCE_TO_STRING, STRING_TO_FLOAT,
    STRING_TO_INT, STRING_TO_VECTOR, TO_STRING, VECTOR_TO_STRING, YARDS_TO_METERS,
};

/// FeetToMeters' factor, the double at 0x00B07D98, and YardsToMeters', the double at 0x00B07DA0, as the exe's bytes
/// hold them: the floats 0.3048 and 0.9114 widened (0.9114 where a yard is 0.9144 m: the exe's own).
const FEET: f32 = 0.3048;
const YARDS: f32 = 0.9114;
/// The x87's default NaN, the "indefinite" (0xFFC00000), and FloatToString's widest field and most decimals
/// (0x006691B4..0x006691C6, 0x006691CE..0x006691E0).
const INDEFINITE: u32 = 0xFFC0_0000;
const WIDEST: usize = 18;
const MOST_DECIMALS: usize = 9;

/// A conversion's case: the cells given (the first on top) and the one cell pushed.
struct Converted {
    case: &'static str,
    given: Vec<Value>,
    pushed: Value,
}

/// Each case of `command` asserted: its one pushed cell, bit for bit for a float.
fn converts(command: u16, cases: Vec<Converted>) {
    for Converted {
        case,
        given,
        pushed: expected,
    } in cases
    {
        let got = one_pushed(command, &given);
        match (&got, &expected) {
            (F(a), F(b)) => assert_eq!(a.to_bits(), b.to_bits(), "{case}: {a} against {b}"),
            _ => assert_eq!(got, expected, "{case}"),
        }
    }
}

/// When a script calls IntToFloat, the script command shall immediately push the int as the nearest float, a tie to the
/// even one, 0 as +0.0. [INTTOFLOAT 0x0064F3A0: FILD at 0x0064F3C1, `FSTP float ptr` at 0x0064F3CB]
#[test]
fn int_to_float_pushes_the_nearest_float() {
    #[rustfmt::skip]
    converts(INT_TO_FLOAT, vec![
        Converted { case: "7", given: vec![I(7)], pushed: F(7.0) },
        Converted { case: "-3", given: vec![I(-3)], pushed: F(-3.0) },
        Converted { case: "12", given: vec![I(12)], pushed: F(12.0) },
        Converted { case: "2^24 + 1 to the even below", given: vec![I(16_777_217)], pushed: F(16_777_216.0) },
        Converted { case: "2^24 + 3 to the even above", given: vec![I(16_777_219)], pushed: F(16_777_220.0) },
        Converted { case: "2^24 + 5 to the even below", given: vec![I(16_777_221)], pushed: F(16_777_220.0) },
        Converted { case: "the greatest int", given: vec![I(i32::MAX)], pushed: F(2_147_483_648.0) },
        Converted { case: "the least int", given: vec![I(i32::MIN)], pushed: F(-2_147_483_648.0) },
        Converted { case: "0, positive", given: vec![I(0)], pushed: F(0.0) },
    ]);
}

/// When a script calls FloatToInt, the script command shall immediately push the float cut toward zero, and the integer
/// indefinite i32::MIN for a NaN, an infinity or a cut past an int. [FLOATTOINT 0x0064F3F0: `_ftol2_sse` 0x008E34F0,
/// CVTTSD2SI at 0x008E3505]
#[test]
fn float_to_int_cuts_toward_zero() {
    #[rustfmt::skip]
    converts(FLOAT_TO_INT, vec![
        Converted { case: "2.9", given: vec![F(2.9)], pushed: I(2) },
        Converted { case: "-2.9", given: vec![F(-2.9)], pushed: I(-2) },
        Converted { case: "0.5", given: vec![F(0.5)], pushed: I(0) },
        Converted { case: "-0.5", given: vec![F(-0.5)], pushed: I(0) },
        Converted { case: "7.0", given: vec![F(7.0)], pushed: I(7) },
        Converted { case: "-2^31 exactly", given: vec![F(-2_147_483_648.0)], pushed: I(i32::MIN) },
        Converted { case: "the greatest float below 2^31", given: vec![F(2_147_483_520.0)], pushed: I(2_147_483_520) },
        Converted { case: "its negation", given: vec![F(-2_147_483_520.0)], pushed: I(-2_147_483_520) },
        Converted { case: "2^31", given: vec![F(2_147_483_648.0)], pushed: I(i32::MIN) },
        Converted { case: "3e9", given: vec![F(3e9)], pushed: I(i32::MIN) },
        Converted { case: "-3e9", given: vec![F(-3e9)], pushed: I(i32::MIN) },
        Converted { case: "the float below -2^31", given: vec![F(-2_147_483_904.0)], pushed: I(i32::MIN) },
        Converted { case: "infinity", given: vec![F(f32::INFINITY)], pushed: I(i32::MIN) },
        Converted { case: "-infinity", given: vec![F(f32::NEG_INFINITY)], pushed: I(i32::MIN) },
        Converted { case: "NaN", given: vec![F(f32::NAN)], pushed: I(i32::MIN) },
    ]);
}

/// When a script calls IntToString, the script command shall immediately push the int's plain signed decimal digits.
/// [INTTOSTRING 0x0064F440: ForScript_IntToString 0x004C2B10, its 31-character buffer 0x004C2B30]
#[test]
fn int_to_string_writes_plain_decimal() {
    #[rustfmt::skip]
    converts(INT_TO_STRING, vec![
        Converted { case: "0", given: vec![I(0)], pushed: st("0") },
        Converted { case: "42", given: vec![I(42)], pushed: st("42") },
        Converted { case: "a million", given: vec![I(1_000_000)], pushed: st("1000000") },
        Converted { case: "-7", given: vec![I(-7)], pushed: st("-7") },
        Converted { case: "-120", given: vec![I(-120)], pushed: st("-120") },
        Converted { case: "the least int", given: vec![I(i32::MIN)], pushed: st("-2147483648") },
        Converted { case: "the greatest int", given: vec![I(i32::MAX)], pushed: st("2147483647") },
    ]);
}

/// A string read as an int, and the int.
struct Read {
    text: &'static str,
    int: i32,
}

/// When a script calls StringToInt or HexStringToInt, the script command shall immediately push `wcstol`'s base-0
/// reading of the string, 0 where it reads no digit. [STRINGTOINT 0x0064F510, the handler HexStringToInt shares;
/// ForScript_StringToInt 0x004C0950, `PUSH 0x0` at 0x004C0975]
#[test]
fn string_to_int_reads_as_wcstol_with_base_0() {
    #[rustfmt::skip]
    let cases = [
        Read { text: "42", int: 42 },
        Read { text: "-17", int: -17 },
        Read { text: "+5", int: 5 },
        Read { text: "0", int: 0 },
        Read { text: "  12abc", int: 12 },
        Read { text: "\t\n-8", int: -8 },
        Read { text: " \t\n\u{b}\u{c}\r7", int: 7 },
        Read { text: "3.9", int: 3 },
        Read { text: "7 8", int: 7 },
        Read { text: "42abc", int: 42 },
        Read { text: "-12z", int: -12 },
        Read { text: "  -42abc", int: -42 },
        Read { text: "0x1F", int: 31 },
        Read { text: "0XfF", int: 255 },
        Read { text: "-0x10", int: -16 },
        Read { text: " -0x10", int: -16 },
        Read { text: "0x1fg", int: 31 },
        Read { text: "0x10", int: 16 },
        Read { text: "010", int: 8 },
        Read { text: "0777", int: 511 },
        Read { text: "09", int: 0 },
        Read { text: "018", int: 1 },
        Read { text: "", int: 0 },
        Read { text: "abc", int: 0 },
        Read { text: "-", int: 0 },
        Read { text: "+", int: 0 },
        Read { text: "x5", int: 0 },
        Read { text: " ", int: 0 },
        Read { text: "--5", int: 0 },
        Read { text: "none", int: 0 },
        Read { text: "2147483647", int: i32::MAX },
        Read { text: "2147483648", int: i32::MAX },
        Read { text: "99999999999999999999999", int: i32::MAX },
        Read { text: "-2147483648", int: i32::MIN },
        Read { text: "-2147483649", int: i32::MIN },
        Read { text: "-99999999999", int: i32::MIN },
        Read { text: "0xFFFFFFFF", int: i32::MAX },
        Read { text: "   \t\n\u{b}\u{c}\r", int: 0 },
        Read { text: "0x", int: 0 },
        Read { text: "0xz", int: 0 },
        Read { text: " \t\n\u{b}\u{c}\r-42rest", int: -42 },
        Read { text: "+077", int: 63 },
        Read { text: "08", int: 0 },
        Read { text: "-010", int: -8 },
        Read { text: "0x1Fg", int: 31 },
        Read { text: "-0X10", int: -16 },
        Read { text: "12.9", int: 12 },
        Read { text: "0x7fffffff", int: i32::MAX },
        Read { text: "0x80000000", int: i32::MAX },
        Read { text: "-0x80000000", int: i32::MIN },
        Read { text: "-0x80000001", int: i32::MIN },
        Read { text: "1", int: 1 },
    ];
    for command in [STRING_TO_INT, HEX_STRING_TO_INT] {
        for Read { text, int } in &cases {
            assert_eq!(
                one_pushed(command, &[st(text)]),
                I(*int),
                "command {command} of {text:?}"
            );
        }
    }
}

/// A string read as a float, and the float.
struct ReadFloat {
    text: &'static str,
    float: f32,
}

/// When a script calls StringToFloat, the script command shall immediately push `wcstod`'s reading of the leading
/// number, e, E, d or D taking an exponent with digits after it, rounded once to a float, 0 without digits.
/// [STRINGTOFLOAT 0x0064F7C0: ForScript_StringToFloat 0x004C09D0, `wcstod` 0x008E84B5, FSTP float at 0x004C09FF;
/// HUGE_VAL 0x00C163B0]
#[test]
fn string_to_float_reads_as_wcstod() {
    #[rustfmt::skip]
    let cases = [
        ReadFloat { text: "4.5", float: 4.5 },
        ReadFloat { text: " \t\n\r\u{b}\u{c}3.25", float: 3.25 },
        ReadFloat { text: "2.5 metres", float: 2.5 },
        ReadFloat { text: "2.5e0 metres", float: 2.5 },
        ReadFloat { text: "12.75.5", float: 12.75 },
        ReadFloat { text: "7.", float: 7.0 },
        ReadFloat { text: ".5x", float: 0.5 },
        ReadFloat { text: " 1.5e2xyz", float: 150.0 },
        ReadFloat { text: "-.5", float: -0.5 },
        ReadFloat { text: "1e2", float: 100.0 },
        ReadFloat { text: "1E2", float: 100.0 },
        ReadFloat { text: "1d2", float: 100.0 },
        ReadFloat { text: "25D-1", float: 2.5 },
        ReadFloat { text: "1.5D-1", float: 0.15 },
        ReadFloat { text: "3e+", float: 3.0 },
        ReadFloat { text: "3dx", float: 3.0 },
        ReadFloat { text: "1e", float: 1.0 },
        ReadFloat { text: "1d", float: 1.0 },
        ReadFloat { text: "2e", float: 2.0 },
        ReadFloat { text: "", float: 0.0 },
        ReadFloat { text: "abc", float: 0.0 },
        ReadFloat { text: "-", float: 0.0 },
        ReadFloat { text: "+", float: 0.0 },
        ReadFloat { text: ".", float: 0.0 },
        ReadFloat { text: "-.e1", float: 0.0 },
        ReadFloat { text: "e5", float: 0.0 },
        ReadFloat { text: "   ", float: 0.0 },
        ReadFloat { text: "-1.5", float: -1.5 },
        ReadFloat { text: "  -2e1z", float: -20.0 },
        ReadFloat { text: "+2", float: 2.0 },
        ReadFloat { text: "  -3.25", float: -3.25 },
        ReadFloat { text: "\t+2", float: 2.0 },
        ReadFloat { text: "0.1", float: 0.1_f64 as f32 },
        ReadFloat { text: "16777217", float: 16_777_216.0 },
        ReadFloat { text: "1e999", float: f32::INFINITY },
        ReadFloat { text: "-1e999", float: f32::NEG_INFINITY },
        ReadFloat { text: " \t\n\u{b}\u{c}\r", float: 0.0 },
        ReadFloat { text: "+.", float: 0.0 },
        ReadFloat { text: "-.", float: 0.0 },
        ReadFloat { text: ".e5", float: 0.0 },
        ReadFloat { text: " \t\n\u{b}\u{c}\r+3.5abc", float: 3.5 },
        ReadFloat { text: ".5", float: 0.5 },
        ReadFloat { text: "5.", float: 5.0 },
        ReadFloat { text: "-12.25", float: -12.25 },
        ReadFloat { text: "1.5e2", float: 150.0 },
        ReadFloat { text: "1.5E-2", float: 0.015 },
        ReadFloat { text: "1.5d2", float: 150.0 },
        ReadFloat { text: "-2.5D-1", float: -0.25 },
        ReadFloat { text: ".5d+2", float: 50.0 },
        ReadFloat { text: "1.5e", float: 1.5 },
        ReadFloat { text: "1.5e+", float: 1.5 },
        ReadFloat { text: "1.5d-x", float: 1.5 },
        ReadFloat { text: "1.2.3", float: 1.2 },
        ReadFloat { text: "1e40", float: f32::INFINITY },
        ReadFloat { text: "-1e40", float: f32::NEG_INFINITY },
    ];
    for ReadFloat { text, float } in cases {
        assert_eq!(one_pushed(STRING_TO_FLOAT, &[st(text)]), F(float), "{text:?}");
    }

    let F(zero) = one_pushed(STRING_TO_FLOAT, &[st("-0.0")]) else {
        panic!("expected float")
    };
    assert_eq!(zero.to_bits(), (-0.0f32).to_bits());
    let long = format!("0.{}1d152", "0".repeat(150));
    assert_eq!(one_pushed(STRING_TO_FLOAT, &[st(&long)]), F(10.0));
}

/// A FloatToString case: the float, the width, the decimals, and the text.
struct Formatted {
    float: f32,
    width: i32,
    decimals: i32,
    text: &'static str,
}

/// When a script calls FloatToString, the script command shall immediately push the CRT's `%*.*f` of the float, the
/// width held to 0..18 and the decimals to 0..9, a tie rounded away from zero and 17 significant digits. [FLOATTOSTRING
/// 0x00669100: the pops 0x00669157, 0x00669193, 0x006691A7; `__fptostr` 0x00903479; `$I10_OUTPUT` 0x009071FF]
#[test]
fn float_to_string_writes_as_the_crt_does() {
    let indefinite = f32::from_bits(INDEFINITE);
    let quiet = f32::from_bits(0x7FC0_0000);
    #[rustfmt::skip]
    let cases = [
        Formatted { float: 2.25, width: 6, decimals: 1, text: "   2.3" },
        Formatted { float: 1.5, width: 6, decimals: 2, text: "  1.50" },
        Formatted { float: 123.25, width: 2, decimals: 2, text: "123.25" },
        Formatted { float: 1.5, width: 0, decimals: 1, text: "1.5" },
        Formatted { float: 1.0, width: -5, decimals: 2, text: "1.00" },
        Formatted { float: 1.0, width: 0, decimals: -3, text: "1" },
        Formatted { float: 0.5, width: 0, decimals: 0, text: "1" },
        Formatted { float: 2.5, width: 0, decimals: 0, text: "3" },
        Formatted { float: 0.125, width: 0, decimals: 2, text: "0.13" },
        Formatted { float: -0.5, width: 0, decimals: 0, text: "-1" },
        Formatted { float: 1e20, width: 0, decimals: 0, text: "100000002004087730000" },
        Formatted { float: -0.001, width: 0, decimals: 2, text: "-0.00" },
        Formatted { float: 9.996, width: 0, decimals: 2, text: "10.00" },
        Formatted { float: 0.006, width: 0, decimals: 2, text: "0.01" },
        Formatted { float: f32::INFINITY, width: 0, decimals: 6, text: "1.#INF00" },
        Formatted { float: f32::INFINITY, width: 0, decimals: 4, text: "1.#INF" },
        Formatted { float: f32::INFINITY, width: 0, decimals: 3, text: "1.#IO" },
        Formatted { float: f32::INFINITY, width: 0, decimals: 2, text: "1.#J" },
        Formatted { float: f32::INFINITY, width: 0, decimals: 1, text: "1.$" },
        Formatted { float: f32::INFINITY, width: 0, decimals: 0, text: "1" },
        Formatted { float: f32::NEG_INFINITY, width: 0, decimals: 6, text: "-1.#INF00" },
        Formatted { float: f32::INFINITY, width: 10, decimals: 4, text: "    1.#INF" },
        Formatted { float: indefinite, width: 0, decimals: 6, text: "-1.#IND00" },
        Formatted { float: indefinite, width: 0, decimals: 4, text: "-1.#IND" },
        Formatted { float: indefinite, width: 0, decimals: 3, text: "-1.#IO" },
        Formatted { float: quiet, width: 0, decimals: 6, text: "1.#QNAN0" },
        Formatted { float: quiet, width: 0, decimals: 4, text: "1.#QNB" },
        Formatted { float: quiet, width: 0, decimals: 2, text: "1.#R" },
        Formatted { float: f32::from_bits(0xFFC0_0001), width: 0, decimals: 5, text: "-1.#QNAN" },
        Formatted { float: f32::from_bits(0x7F80_0001), width: 0, decimals: 5, text: "1.#QNAN" },
    ];
    for Formatted {
        float,
        width,
        decimals,
        text,
    } in cases
    {
        let got = one_pushed(FLOAT_TO_STRING, &[F(float), I(width), I(decimals)]);
        assert_eq!(got, st(text), "{float}, {width}, {decimals}");
    }
    // The widest field and the most decimals.
    let widest = WIDEST;
    let wide = one_pushed(FLOAT_TO_STRING, &[F(1.0), I(25), I(0)]);
    assert_eq!(wide, st(&format!("{:>widest$}", "1")));
    let most = one_pushed(FLOAT_TO_STRING, &[F(0.5), I(0), I(12)]);
    assert_eq!(most, st(&format!("0.5{}", "0".repeat(MOST_DECIMALS - 1))));
}

/// When a script calls GetStringLength, the script command shall immediately push the string's length in UTF-16 units.
/// [GETSTRINGLENGTH 0x00657CC0: the wide string's size [ESP+0x18], StackPushInteger 0x00657D36]
#[test]
fn get_string_length_counts_utf16_units() {
    #[rustfmt::skip]
    converts(GET_STRING_LENGTH, vec![
        Converted { case: "ASCII", given: vec![st("abcd")], pushed: I(4) },
        Converted { case: "a letter in the BMP", given: vec![st("é")], pushed: I(1) },
        Converted { case: "two ideographs", given: vec![st("日本")], pushed: I(2) },
        Converted { case: "a character past the BMP", given: vec![st("😀")], pushed: I(2) },
        Converted { case: "mixed", given: vec![st("a😀b")], pushed: I(4) },
        Converted { case: "the empty string", given: vec![st("")], pushed: I(0) },
    ]);
}

/// When a script calls ObjectToString, the script command shall immediately push the id as `%d` writes it, signed and
/// looked up nowhere. [OBJECTTOSTRING 0x0064F890: "%d" at 0x00AEA900]
#[test]
fn object_to_string_writes_the_id_signed() {
    #[rustfmt::skip]
    converts(OBJECT_TO_STRING, vec![
        Converted { case: "an id of nothing", given: vec![O(12345)], pushed: st("12345") },
        Converted { case: "a large id", given: vec![O(0x7F00_0001)], pushed: st("2130706433") },
        Converted { case: "OBJECT_INVALID", given: vec![O(OBJECT_INVALID)], pushed: st("-1") },
        Converted { case: "the top bit set", given: vec![O(0x8000_0000)], pushed: st("-2147483648") },
        Converted { case: "-2", given: vec![O(0xFFFF_FFFE)], pushed: st("-2") },
        Converted { case: "0", given: vec![O(0)], pushed: st("0") },
        Converted { case: "7", given: vec![O(7)], pushed: st("7") },
        Converted { case: "the greatest positive", given: vec![O(0x7FFF_FFFF)], pushed: st("2147483647") },
    ]);
}

/// When a script calls IntToHexString, the script command shall immediately push `0x%08x` of the int's 32 bits.
/// [INTTOHEXSTRING 0x0064FBC0: "0x%08x" at 0x00B07D88]
#[test]
fn int_to_hex_string_writes_eight_lowercase_digits() {
    #[rustfmt::skip]
    converts(INT_TO_HEX_STRING, vec![
        Converted { case: "a value", given: vec![I(0x1234_5678)], pushed: st("0x12345678") },
        Converted { case: "0", given: vec![I(0)], pushed: st("0x00000000") },
        Converted { case: "255", given: vec![I(255)], pushed: st("0x000000ff") },
        Converted { case: "0x100000", given: vec![I(0x10_0000)], pushed: st("0x00100000") },
        Converted { case: "lowercase", given: vec![I(0xAB_CDEF)], pushed: st("0x00abcdef") },
        Converted { case: "the greatest int", given: vec![I(0x7FFF_FFFF)], pushed: st("0x7fffffff") },
        Converted { case: "-1", given: vec![I(-1)], pushed: st("0xffffffff") },
        Converted { case: "the least int", given: vec![I(i32::MIN)], pushed: st("0x80000000") },
        Converted { case: "-256", given: vec![I(-256)], pushed: st("0xffffff00") },
    ]);
}

/// When a script calls IntToChar, the script command shall immediately push the decimal digits of the int's low byte
/// read signed, not a character. [INTTOCHAR 0x0064FCA0: `MOVSX ECX, byte ptr` at 0x0064FD0B; ForScript_IntToString
/// 0x004C2B10]
#[test]
fn int_to_char_writes_the_low_byte_signed() {
    #[rustfmt::skip]
    converts(INT_TO_CHAR, vec![
        Converted { case: "65", given: vec![I(65)], pushed: st("65") },
        Converted { case: "97", given: vec![I(97)], pushed: st("97") },
        Converted { case: "0x141's low byte", given: vec![I(0x141)], pushed: st("65") },
        Converted { case: "256", given: vec![I(256)], pushed: st("0") },
        Converted { case: "0x7FFFFF05's low byte", given: vec![I(0x7FFF_FF05)], pushed: st("5") },
        Converted { case: "200", given: vec![I(200)], pushed: st("-56") },
        Converted { case: "255", given: vec![I(255)], pushed: st("-1") },
        Converted { case: "128", given: vec![I(128)], pushed: st("-128") },
        Converted { case: "-1", given: vec![I(-1)], pushed: st("-1") },
        Converted { case: "the least int", given: vec![I(i32::MIN)], pushed: st("0") },
        Converted { case: "0", given: vec![I(0)], pushed: st("0") },
        Converted { case: "7", given: vec![I(7)], pushed: st("7") },
        Converted { case: "127", given: vec![I(127)], pushed: st("127") },
    ]);
}

/// When a script calls CharToInt, the script command shall immediately push the string's first UTF-16 unit
/// zero-extended, 0 for the empty string. [CHARTOINT 0x006692A0: `MOVZX EAX, word ptr [EAX]` at 0x0066931A]
#[test]
fn char_to_int_answers_the_first_unit() {
    #[rustfmt::skip]
    converts(CHAR_TO_INT, vec![
        Converted { case: "A", given: vec![st("A")], pushed: I(65) },
        Converted { case: "AB", given: vec![st("AB")], pushed: I(65) },
        Converted { case: "a", given: vec![st("a")], pushed: I(97) },
        Converted { case: "0", given: vec![st("0")], pushed: I(48) },
        Converted { case: "U+FFFF", given: vec![st("\u{FFFF}")], pushed: I(65535) },
        Converted { case: "U+8000", given: vec![st("\u{8000}x")], pushed: I(0x8000) },
        Converted { case: "é", given: vec![st("\u{E9}")], pushed: I(0xE9) },
        Converted { case: "past the BMP, its high surrogate", given: vec![st("\u{1F600}")], pushed: I(0xD83D) },
        Converted { case: "the empty string", given: vec![st("")], pushed: I(0) },
    ]);
}

/// When a script calls FeetToMeters or YardsToMeters, the script command shall immediately push the float times the
/// command's double factor, rounded once to a float. [FEETTOMETERS 0x0064FD70: `FMUL double ptr` at 0x0064FD95, `FSTP
/// float` at 0x0064FDA1; YARDSTOMETERS 0x0064FDD0, its factor 0x00B07DA0]
#[test]
fn feet_and_yards_to_meters_round_the_double_product_once() {
    // Both factors are exact binary32 values, so a single float multiply gives the required rounding.
    for (command, factor) in [(FEET_TO_METERS, FEET), (YARDS_TO_METERS, YARDS)] {
        let samples = [
            1.0f32, 3.3, 7.77, 10.0, 100.0, 12345.678, 0.1, 1e-3, 99.99, 0.0, -0.0, -10.0,
        ];
        let mut rows: Vec<Converted> = samples
            .iter()
            .map(|&x| Converted {
                case: "a sample",
                given: vec![F(x)],
                pushed: F(x * factor),
            })
            .collect();
        rows.extend((1..=1000).map(|n| {
            let x = n as f32 * 1.37;
            Converted {
                case: "a multiple of 1.37",
                given: vec![F(x)],
                pushed: F(x * factor),
            }
        }));
        rows.push(Converted {
            case: "infinity",
            given: vec![F(f32::INFINITY)],
            pushed: F(f32::INFINITY),
        });
        rows.push(Converted {
            case: "-infinity",
            given: vec![F(f32::NEG_INFINITY)],
            pushed: F(f32::NEG_INFINITY),
        });
        converts(command, rows);
        let nan = one_pushed(command, &[F(f32::NAN)]);
        assert!(matches!(nan, F(f) if f.is_nan()), "{nan:?}");
    }
}

/// A vector written as text.
struct Written {
    vector: [f32; 3],
    text: &'static str,
}

/// When a script calls VectorToString, the script command shall immediately push `%f %f %f` of x, y and z as the MSVC
/// CRT writes them: six decimals, a tie away from zero, the CRT's words for a value not finite. [VECTORTOSTRING
/// 0x0064F9D0: StackPopVector 0x00A2F460, "%f %f %f" at 0x00AF7090]
#[test]
fn vector_to_string_writes_as_the_crt_does() {
    #[rustfmt::skip]
    let cases = [
        Written { vector: [1.0, 2.0, 3.0], text: "1.000000 2.000000 3.000000" },
        Written { vector: [-4.0, 0.0, 7.0], text: "-4.000000 0.000000 7.000000" },
        Written { vector: [0.5, 0.1, 123_456.79], text: "0.500000 0.100000 123456.789063" },
        Written { vector: [1e-7, 1e10, -2.5], text: "0.000000 10000000000.000000 -2.500000" },
        Written { vector: [0.0078125, 0.0234375, -0.0078125], text: "0.007813 0.023438 -0.007813" },
        Written { vector: [-0.0, 0.0, -0.0], text: "-0.000000 0.000000 -0.000000" },
        Written { vector: [f32::INFINITY, f32::NEG_INFINITY, f32::from_bits(INDEFINITE)], text: "1.#INF00 -1.#INF00 -1.#IND00" },
        Written { vector: [f32::from_bits(0x7FC0_0000), f32::from_bits(0xFFC0_0001), 0.0], text: "1.#QNAN0 -1.#QNAN0 0.000000" },
    ];
    for Written {
        vector: [x, y, z],
        text,
    } in cases
    {
        assert_eq!(
            one_pushed(VECTOR_TO_STRING, &[F(z), F(y), F(x)]),
            st(text),
            "{x} {y} {z}"
        );
    }
}

/// When a script calls StringToVector, the script command shall immediately push the zero vector whatever the string,
/// the exe formatting into it where it meant to read it. [STRINGTOVECTOR 0x0064FAD0: Format 0x004C3030 at 0x0064FB68]
#[test]
fn string_to_vector_is_the_zero_vector() {
    for text in [
        "1 2 3",
        "1.5 -2.25 300",
        "1 2.5 -3",
        "0.000000 1.000000 2.000000",
        "  7",
        "abc",
        "",
    ] {
        assert_eq!(
            pushed(STRING_TO_VECTOR, &[st(text)]),
            [F(0.0), F(0.0), F(0.0)],
            "{text:?}"
        );
    }
}

/// When a script calls ToString, the script command shall immediately push a float's `%f` and, for a string, the text
/// "(can not cast variable to string)". [TOSTRING 0x00668F30]
#[test]
fn to_string_writes_a_float_and_refuses_a_string() {
    #[rustfmt::skip]
    converts(TO_STRING, vec![
        Converted { case: "a float", given: vec![F(1.5)], pushed: st("1.500000") },
        Converted { case: "a string", given: vec![st("x")], pushed: st("(can not cast variable to string)") },
    ]);
}

/// When a script calls ResourceToString, the script command shall immediately push the resource's text unchanged.
/// [RESOURCETOSTRING 0x00655E90: operator= 0x00655F1E, StackPushString 0x00655F2E]
#[test]
fn resource_to_string_gives_the_text_unchanged() {
    for text in ["gen00fl_alistair", "BHM700_FirstDoor.dlg", "a.NCS", ""] {
        assert_eq!(one_pushed(RESOURCE_TO_STRING, &[res(text)]), st(text), "{text:?}");
    }
}
