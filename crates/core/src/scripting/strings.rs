//! Script functions of maths, vectors and strings (dev/plan.md, workstream 3): pure functions
//! of their arguments, by their script.ldf numbers. Angles are in degrees (NWN's; Dragon Age's
//! not read).

use std::sync::Arc;

use crate::scripting::value::Value;

pub(crate) fn text(s: impl Into<Arc<str>>) -> Value {
    Value::String(s.into())
}

/// A script string as the exe holds it, an MSVC `std::wstring`: its UTF-16 units, which every length, position and count
/// of the string commands counts (DAOLib dev/script_commands/strings.md).
fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn from_units(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

/// A count or position as the string commands compare it: unsigned, so a negative one is a huge one (strings.md "Shared
/// facts": `jb`/`jae`/`ja`).
fn unsigned(n: i32) -> usize {
    n as u32 as usize
}

/// `ForScript_InsertString` (0x004C25D0): `s` put into `dest` before unit `at`, where `at` is not past the end (compared
/// unsigned: a negative position is a huge one); past it `dest` stays as it is, with no failure.
pub(crate) fn insert_string(dest: &str, s: &str, at: i32) -> String {
    let d = units(dest);
    let at = unsigned(at);
    if at > d.len() {
        return dest.to_owned();
    }
    let mut out = d[..at].to_vec();
    out.extend(units(s));
    out.extend_from_slice(&d[at..]);
    from_units(&out)
}

/// `StringRight` (0x00650030): the last `min(n, len)` units, `n` unsigned, so a negative count gives the whole string.
pub(crate) fn string_right(s: &str, n: i32) -> String {
    let u = units(s);
    let n = unsigned(n).min(u.len());
    from_units(&u[u.len() - n..])
}

/// `StringLeft` (0x00650170): the first `min(n, len)` units, `n` unsigned.
pub(crate) fn string_left(s: &str, n: i32) -> String {
    let u = units(s);
    from_units(&u[..unsigned(n).min(u.len())])
}

/// `SubString` (0x006503F0): `std::wstring::substr(start, count)` (0x004C3250 at 0x006504B3), which is
/// `min(count, len - start)` units from `start`, both unsigned: the rest of the string where `count` is negative or too
/// long, nothing where `start` is the length itself.
///
/// Left: a `start` past the end (a negative one among them). The exe's `substr` throws `std::out_of_range` there (as
/// [`crate::trim`] has it), and the handler has no catch, only its unwind frame (0x00AA4BA8, which destroys
/// the two strings); neither have `ExecuteCommand` (0x0064DD60), `RunLoadedScript` (0x00A31D00), `RunScript`
/// (0x00A31E70) nor `RunScriptSituation` (0x00A320B0). So the exe pushes no string and the script goes no further: there
/// is no answer of the exe's to port, and a script that got there would not have shipped running. The empty string here
/// stands in for it and is not the exe's. 0x004C3250 is the library's `std::wstring::substr` by the decompile's name for
/// the call at 0x006504B3.
pub(crate) fn sub_string(s: &str, start: i32, count: i32) -> String {
    let u = units(s);
    let start = unsigned(start);
    if start > u.len() {
        return String::new();
    }
    from_units(&u[start..start + unsigned(count).min(u.len() - start)])
}

/// `FindSubString` (0x00650550, `std::wstring::find` 0x004C0F70): the unit index of the first match at or after `start`
/// (unsigned: past the end, or negative, finds nothing), exact in case; -1 for none. An empty `sub` is found at `start`
/// (`std::wstring::find` 0x004C0F70 answers -1 past the end, then its search 0x004C03F0 returns the start (its param_3) for a length-0 `sub` not past the end).
pub(crate) fn find_sub_string(s: &str, sub: &str, start: i32) -> i32 {
    let (u, sub) = (units(s), units(sub));
    let start = unsigned(start);
    if start > u.len() {
        return -1;
    }
    if sub.is_empty() {
        return start as i32;
    }
    u[start..]
        .windows(sub.len())
        .position(|w| w == sub)
        .map_or(-1, |i| (start + i) as i32)
}

/// What C's `isspace` skips before a number.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// The base `atol` (0x008E53AC) passes the CRT's `strtol` (0x008E53AC pushes 0xA).
const ATOL_BASE: u32 = 10;

/// The sign, value and overflow of a number as the CRT's integer parsers read it: with base 0, `0x` or `0X` hex, else a
/// leading `0` octal, else decimal; with base 10, decimal; as far as digits go.
fn crt_integer(s: &str, base: u32) -> (bool, u64, bool) {
    let s = s.trim_start_matches(is_space);
    let (negative, s) = match s.chars().next() {
        Some('-') => (true, &s[1..]),
        Some('+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (radix, digits) = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        _ if base != 0 => (base, s),
        Some(rest) => (16, rest),
        None if s.starts_with('0') => (8, s),
        None => (10, s),
    };
    let (mut value, mut overflow) = (0u64, false);
    for d in digits.chars().map_while(|c| c.to_digit(radix)) {
        match value
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(u64::from(d)))
        {
            Some(v) => value = v,
            None => overflow = true,
        }
    }
    (negative, value, overflow)
}

/// `wcstol(s, &end, 0)`, which `ForScript_StringToInt` (0x004C0950) is, for StringToInt and HexStringToInt alike (one
/// handler, 0x0064F510): blanks, a sign, the base from the prefix, read as far as digits go; 0 for none, the type's end
/// where it overflows (a 32-bit `long`). Nothing reports a parse error.
pub fn wcstol(s: &str) -> i32 {
    long(crt_integer(s, 0))
}

/// `atol` (0x008E53AC, the `atoi` the exe's GUI commands call): `strtol(s, NULL, 10)` (0x008E5CAC): blanks, a sign,
/// decimal digits as far as they go; 0 for none, the type's end where it overflows (a 32-bit `long`).
pub fn atol(s: &str) -> i32 {
    long(crt_integer(s, ATOL_BASE))
}

/// A parsed sign, value and overflow as a 32-bit `long`, clamped to its ends as `strtol` and `wcstol` do.
fn long((negative, value, overflow): (bool, u64, bool)) -> i32 {
    if negative {
        if overflow || value > 1 << 31 {
            i32::MIN
        } else {
            (value as i64).wrapping_neg() as i32
        }
    } else if overflow || value > i32::MAX as u64 {
        i32::MAX
    } else {
        value as i32
    }
}

/// `wcstoul(s, &end, 0)`, which `String::WideToLong` (0x004C0990) is: as `wcstol` but unsigned: past the end `u32::MAX`,
/// and a minus sign negates the value modulo 2^32 (the CRT's).
pub(crate) fn wcstoul(s: &str) -> u32 {
    let (negative, value, overflow) = crt_integer(s, 0);
    if overflow || value > u64::from(u32::MAX) {
        u32::MAX
    } else if negative {
        (value as u32).wrapping_neg()
    } else {
        value as u32
    }
}

/// `ForScript_StringToFloat` (0x004C09D0): the CRT's `wcstod` (0x008E84B5) of the string, narrowed to a float. Blanks, a
/// sign, digits with a point and an `e`, `E`, `d` or `D` exponent (the CRT's, 0x0064F82B) are read as far as they go; no
/// digits gives 0, trailing junk is ignored, the C locale's point. Open, on #169: whether this CRT reads an `inf` or `nan`
/// word. Left: its 25-digit mantissa and the 80-bit rounding before the float (dev/ledger_notes.csv, 0x0064f830).
pub fn wcstod_f32(s: &str) -> f32 {
    let s = s.trim_start_matches(is_space);
    let b = s.as_bytes();
    let mut end = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let whole = digits(end);
    end += whole;
    let mut fraction = 0;
    if b.get(end) == Some(&b'.') {
        fraction = digits(end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return 0.0;
    }
    if matches!(b.get(end), Some(b'e' | b'E' | b'd' | b'D')) {
        let sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    // Rust's parser takes `e` alone.
    s[..end]
        .replace(['d', 'D'], "e")
        .parse::<f64>()
        .map_or(0.0, |d| d as f32)
}

/// The CRT's `%f` of a float widened to a double (`ECString::Format` with `L"%f %f %f"`, the CALL at 0x0064FA6F): the exact
/// decimal expansion rounded half away from zero (Rust's `{:.6}` rounds a tie to even), and for a value that is not finite
/// the CRT's own words: `1.#INF00`, `1.#QNAN0`, and `-1.#IND00` for the x87's default NaN (the negative quiet NaN), each with
/// its sign.
pub(crate) fn msvc_fixed(f: f32) -> String {
    let sign = if f.is_sign_negative() { "-" } else { "" };
    if f.is_infinite() {
        return format!("{sign}1.#INF00");
    }
    if f.is_nan() {
        return if f.to_bits() == (-f32::NAN).to_bits() {
            "-1.#IND00".to_owned()
        } else {
            format!("{sign}1.#QNAN0")
        };
    }
    let magnitude = f64::from(f.abs());
    // Rust's `{:.6}` is the exact expansion rounded, so only an exact tie can come out apart from the CRT's. At a tie the
    // double just above is shown instead: away from zero, where Rust rounds the tie itself to even.
    let shown = if is_tie_at_six_places(f) {
        f64::from_bits(magnitude.to_bits() + 1)
    } else {
        magnitude
    };
    format!("{sign}{shown:.6}")
}

/// Whether a float lies exactly halfway between two numbers of six decimal places. Its magnitude is `m * 2^e` with `m`
/// odd; 10^6 times it is an integer and a half when `2 * 10^6 * m * 2^e` (that is `5^6 * m * 2^(e + 7)`) is an odd
/// integer, which is when `e` is exactly -7.
fn is_tie_at_six_places(f: f32) -> bool {
    let bits = f.abs().to_bits();
    let (biased, fraction) = (bits >> 23, bits & 0x7F_FFFF);
    // A subnormal's exponent is the least normal's, -126, less the 23 bits of its fraction; a normal's has the hidden bit.
    let (m, e) = if biased == 0 {
        (fraction, -149)
    } else {
        (fraction | 0x80_0000, biased as i32 - 150)
    };
    m != 0 && e + m.trailing_zeros() as i32 == -7
}

/// The type byte of a string array.
pub(crate) const STRINGS: u8 = 0x42;

#[cfg(test)]
mod tests {
    use super::*;

    /// `atol` (0x008E53AC, `strtol` base 10), as `ListTacticItems` 0x00714770 reads its argument: blanks, a sign,
    /// decimal digits as far as they go, the rest ignored; no digits is 0. Base 10: no hex or octal prefix.
    #[test]
    fn atol_reads_leading_decimal_digits_of_the_whole_string() {
        assert_eq!(atol("3"), 3);
        assert_eq!(atol("  \t-12"), -12);
        assert_eq!(atol("+7"), 7);
        assert_eq!(atol("5abc"), 5);
        assert_eq!(atol("3.7"), 3);
        assert_eq!(atol("1e2"), 1);
        assert_eq!(atol("4 9"), 4);
        assert_eq!(atol("x 5"), 0);
        assert_eq!(atol(""), 0);
        assert_eq!(atol("-"), 0);
        assert_eq!(atol("0x10"), 0);
        assert_eq!(atol("010"), 10);
        assert_eq!(atol("09"), 9);
    }

    /// `atol` clamps past a 32-bit long, as `strtol` does: `LONG_MAX`, or `LONG_MIN` for a negative, never wrapped.
    #[test]
    fn atol_clamps_past_the_long_range() {
        assert_eq!(atol("2147483647"), i32::MAX);
        assert_eq!(atol("2147483648"), i32::MAX);
        assert_eq!(atol("99999999999999999999999"), i32::MAX);
        assert_eq!(atol("-2147483648"), i32::MIN);
        assert_eq!(atol("-2147483649"), i32::MIN);
        assert_eq!(atol("-99999999999999999999999"), i32::MIN);
    }

    /// 0x004C09BD: `String::WideToLong` is `_wcstoul(text, &end, 0)`; decimal text is its unsigned value.
    #[test]
    fn wide_to_long_0x004c0990_reads_decimal() {
        assert_eq!(wcstoul("255"), 255);
        assert_eq!(
            wcstoul("4294967295"),
            u32::MAX,
            "the greatest unsigned long, not clamped as a long"
        );
    }

    /// 0x004C09B5 pushes base 0: a `0x` or `0X` prefix reads hex.
    #[test]
    fn wide_to_long_0x004c0990_reads_hex_after_0x() {
        assert_eq!(wcstoul("0xff"), 255);
        assert_eq!(wcstoul("0XFF"), 255);
        assert_eq!(wcstoul("0xFFFFFFFF"), u32::MAX);
    }

    /// 0x004C09B5 pushes base 0: a leading `0` reads octal, so an 8 or 9 ends the digits.
    #[test]
    fn wide_to_long_0x004c0990_reads_octal_after_0() {
        assert_eq!(wcstoul("0377"), 255);
        assert_eq!(wcstoul("08"), 0);
        assert_eq!(wcstoul("0"), 0);
    }

    /// `_wcstoul` (0x008E8388) skips C's blanks before the number.
    #[test]
    fn wide_to_long_0x004c0990_skips_leading_blanks() {
        assert_eq!(wcstoul(" \t\n\u{b}\u{c}\r255"), 255);
    }

    /// `_wcstoul` reads as far as the base's digits go; the rest is ignored (the end pointer is discarded, 0x004C09C5).
    #[test]
    fn wide_to_long_0x004c0990_stops_at_the_first_non_digit() {
        assert_eq!(wcstoul("255 rest"), 255);
        assert_eq!(wcstoul("0x1Fg"), 31);
        assert_eq!(wcstoul("12.9"), 12);
    }

    /// Text with no digits is 0.
    #[test]
    fn wide_to_long_0x004c0990_reads_no_digits_as_zero() {
        assert_eq!(wcstoul(""), 0);
        assert_eq!(wcstoul("abc"), 0);
        assert_eq!(wcstoul("0x"), 0);
        assert_eq!(wcstoul("   "), 0);
    }

    /// A `+` is taken; a `-` negates the value modulo 2^32.
    #[test]
    fn wide_to_long_0x004c0990_takes_a_sign_and_wraps_a_minus() {
        assert_eq!(wcstoul("+255"), 255);
        assert_eq!(wcstoul("-1"), u32::MAX);
        assert_eq!(wcstoul("-255"), 0xFFFF_FF01);
        assert_eq!(wcstoul("-0x10"), 0xFFFF_FFF0);
    }

    /// A value past 32 bits is ULONG_MAX whatever its sign.
    #[test]
    fn wide_to_long_0x004c0990_is_the_greatest_past_32_bits() {
        assert_eq!(wcstoul("4294967296"), u32::MAX);
        assert_eq!(wcstoul("-4294967296"), u32::MAX);
        assert_eq!(wcstoul("99999999999999999999999"), u32::MAX);
        assert_eq!(wcstoul("0x100000000"), u32::MAX);
    }

    /// `CCCreature::OnAnimationEvent` (0x006C0BF0, case 8) files the event string's integer at +0xCF4: a string reading
    /// 0 leaves the flag clear, so `PartyPickerEntry::Update` does not end the effect; any other sets it.
    #[test]
    fn an_event_string_of_zero_does_not_set_the_flag() {
        assert_eq!(wcstol("0"), 0);
        assert_eq!(wcstol(""), 0);
        assert_ne!(wcstol("1"), 0);
        assert_ne!(wcstol("0x10"), 0);
    }
}
