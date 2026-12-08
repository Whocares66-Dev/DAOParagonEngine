//! Script functions of maths, vectors and strings (dev/plan.md, workstream 3): pure functions
//! of their arguments, by their script.ldf numbers. Angles are in degrees (NWN's; Dragon Age's
//! not read).

use std::sync::Arc;

use crate::scripting::value::Value;

pub(crate) fn text(s: impl Into<Arc<str>>) -> Value {
    Value::String(s.into())
}

/// A script string as the exe holds it, an MSVC `std::wstring`: its UTF-16 units, which every length, position and
/// count of the string commands counts (DAOLib dev/script_commands/strings.md).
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

/// `ForScript_InsertString` (0x004C25D0): `s` put into `dest` before unit `at`, where `at` is not past the end
/// (compared unsigned: a negative position is a huge one); past it `dest` stays as it is, with no failure.
pub(crate) fn insert_string(dest: &str, s: &str, at: i32) -> String {
    let at = unsigned(at);
    if dest.is_ascii() && s.is_ascii() {
        if at > dest.len() {
            return dest.to_owned();
        }
        let mut out = String::with_capacity(dest.len() + s.len());
        out.push_str(&dest[..at]);
        out.push_str(s);
        out.push_str(&dest[at..]);
        return out;
    }
    let d = units(dest);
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
    if s.is_ascii() {
        let n = unsigned(n).min(s.len());
        return s[s.len() - n..].to_owned();
    }
    let u = units(s);
    let n = unsigned(n).min(u.len());
    from_units(&u[u.len() - n..])
}

/// `StringLeft` (0x00650170): the first `min(n, len)` units, `n` unsigned.
pub(crate) fn string_left(s: &str, n: i32) -> String {
    if s.is_ascii() {
        return s[..unsigned(n).min(s.len())].to_owned();
    }
    let u = units(s);
    from_units(&u[..unsigned(n).min(u.len())])
}

/// `SubString` (0x006503F0): `ECString::CheckedSubstring(start, count)` (0x004C3250 at 0x006504B3), which is
/// `min(count, len - start)` units from `start`, both unsigned: the rest of the string where `count` is negative or too
/// long, nothing where `start` is the length itself. A `start` past the end (a negative one among them) answers the
/// empty string the function made first (`CMP ECX, EAX; JA` at 0x004C3294..0x004C32A2 passes over the copy); it is
/// the engine's own checked wrapper, not the library's `substr`, and throws nothing.
pub(crate) fn sub_string(s: &str, start: i32, count: i32) -> String {
    let start = unsigned(start);
    if s.is_ascii() {
        if start > s.len() {
            return String::new();
        }
        return s[start..start + unsigned(count).min(s.len() - start)].to_owned();
    }
    let u = units(s);
    if start > u.len() {
        return String::new();
    }
    from_units(&u[start..start + unsigned(count).min(u.len() - start)])
}

/// `FindSubString` (0x00650550, `std::wstring::find` 0x004C0F70): the unit index of the first match at or after `start`
/// (unsigned: past the end, or negative, finds nothing), exact in case; -1 for none. An empty `sub` is found at `start`
/// (`std::wstring::find` 0x004C0F70 answers -1 past the end, then its search 0x004C03F0 returns the start (its param_3)
/// for a length-0 `sub` not past the end).
pub(crate) fn find_sub_string(s: &str, sub: &str, start: i32) -> i32 {
    let start = unsigned(start);
    if s.is_ascii() && sub.is_ascii() {
        if start > s.len() {
            return -1;
        }
        if sub.is_empty() {
            return start as i32;
        }
        return s[start..].find(sub).map_or(-1, |i| (start + i) as i32);
    }
    let (u, sub) = (units(s), units(sub));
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

/// Skips leading C `isspace` ASCII bytes (`' '`, `'\t'`, `'\n'`, `'\v'`, `'\f'`, `'\r'`).
fn trim_c_spaces(mut b: &[u8]) -> &[u8] {
    while let [b' ' | b'\t' | b'\n' | 0x0b | 0x0c | 0x0d, rest @ ..] = b {
        b = rest;
    }
    b
}

/// The base `atol` (0x008E53AC) passes the CRT's `strtol` (0x008E53AC pushes 0xA).
const ATOL_BASE: u32 = 10;

/// The sign, value and overflow of a number as the CRT's integer parsers read it: with base 0, `0x` or `0X` hex, else a
/// leading `0` octal, else decimal; with base 10, decimal; as far as digits go.
fn crt_integer(s: &str, base: u32) -> (bool, u64, bool) {
    let b = trim_c_spaces(s.as_bytes());
    let (negative, b) = match b {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, b),
    };
    let (radix, digits) = if base != 0 {
        (base, b)
    } else {
        match b {
            [b'0', b'x' | b'X', rest @ ..] => (16, rest),
            [b'0', ..] => (8, b),
            _ => (10, b),
        }
    };
    let (mut value, mut overflow) = (0u64, false);
    for d in digits.iter().map_while(|&c| (c as char).to_digit(radix)) {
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

/// `wcstoul(s, &end, 0)`, which `String::WideToLong` (0x004C0990) is: as `wcstol` but unsigned: past the end
/// `u32::MAX`, and a minus sign negates the value modulo 2^32 (the CRT's).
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

/// `ForScript_StringToFloat` (0x004C09D0): the CRT's `wcstod` (0x008E84B5) of the string, narrowed to a float. Blanks,
/// a sign, digits with a point and an `e`, `E`, `d` or `D` exponent (the CRT's, 0x0064F82B) are read as far as they go;
/// no digits gives 0, trailing junk is ignored, the C locale's point. Open, on #169: whether this CRT reads an `inf` or
/// `nan` word. Left: its 25-digit mantissa and the 80-bit rounding before the float (dev/ledger_notes.csv, 0x0064f830).
pub fn wcstod_f32(s: &str) -> f32 {
    let b = trim_c_spaces(s.as_bytes());
    let s = &s[s.len() - b.len()..];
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
    let mut d_exp = None;
    if let Some(&exp_char @ (b'e' | b'E' | b'd' | b'D')) = b.get(end) {
        let sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(end + 1 + sign);
        if exponent > 0 {
            if matches!(exp_char, b'd' | b'D') {
                d_exp = Some(end);
            }
            end += 1 + sign + exponent;
        }
    }
    // Rust's parser takes `e` alone; rewrite a `d`/`D` exponent on the stack in the common case.
    let parsed = match d_exp {
        None => s[..end].parse::<f64>(),
        Some(exp) if end <= 128 => {
            let mut buf = [0u8; 128];
            buf[..end].copy_from_slice(&b[..end]);
            buf[exp] = b'e';
            std::str::from_utf8(&buf[..end]).unwrap_or("").parse::<f64>()
        }
        Some(_) => s[..end].replace(['d', 'D'], "e").parse::<f64>(),
    };
    parsed.map_or(0.0, |d| d as f32)
}

/// The CRT's `%f` of a float widened to a double (`ECString::Format` with `L"%f %f %f"`, the CALL at 0x0064FA6F): the
/// exact decimal expansion rounded half away from zero (Rust's `{:.6}` rounds a tie to even), and for a value that is
/// not finite the CRT's own words: `1.#INF00`, `1.#QNAN0`, and `-1.#IND00` for the x87's default NaN (the negative
/// quiet NaN), each with its sign.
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
    // Rust's `{:.6}` is the exact expansion rounded, so only an exact tie can come out apart from the CRT's. At a tie
    // the double just above is shown instead: away from zero, where Rust rounds the tie itself to even.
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
    // A subnormal's exponent is the least normal's, -126, less the 23 bits of its fraction; a normal's has the hidden
    // bit.
    let (m, e) = if biased == 0 {
        (fraction, -149)
    } else {
        (fraction | 0x80_0000, biased as i32 - 150)
    };
    m != 0 && e + m.trailing_zeros() as i32 == -7
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `atol` (0x008E53AC, `strtol` base 10), as `ListTacticItems` 0x00714770 reads its argument: blanks, a sign,
    /// decimal digits as far as they go, the rest ignored; no digits is 0. Base 10: no hex or octal prefix. Past a
    /// 32-bit long it clamps, as `strtol` does: `LONG_MAX`, or `LONG_MIN` for a negative, never wrapped.
    #[test]
    fn atol_reads_leading_decimal_digits_and_clamps_past_the_long_range() {
        let rows: [(&str, i32); 19] = [
            ("3", 3),
            ("  \t-12", -12),
            ("+7", 7),
            ("5abc", 5),
            ("3.7", 3),
            ("1e2", 1),
            ("4 9", 4),
            ("x 5", 0),
            ("", 0),
            ("-", 0),
            ("0x10", 0),
            ("010", 10),
            ("09", 9),
            ("2147483647", i32::MAX),
            ("2147483648", i32::MAX),
            ("99999999999999999999999", i32::MAX),
            ("-2147483648", i32::MIN),
            ("-2147483649", i32::MIN),
            ("-99999999999999999999999", i32::MIN),
        ];
        for (text, want) in rows {
            assert_eq!(atol(text), want, "{text:?}");
        }
    }

    /// `String::WideToLong` (0x004C0990) is `_wcstoul(text, &end, 0)` (0x004C09BD), base 0 pushed at 0x004C09B5.
    #[test]
    fn wide_to_long_0x004c0990_reads_as_wcstoul_base_0() {
        let rows: [(&str, &str, u32); 26] = [
            ("decimal text is its unsigned value", "255", 255),
            (
                "the greatest unsigned long, not clamped as a long",
                "4294967295",
                u32::MAX,
            ),
            ("a 0x prefix reads hex", "0xff", 255),
            ("a 0X prefix reads hex", "0XFF", 255),
            ("hex to the greatest", "0xFFFFFFFF", u32::MAX),
            ("a leading 0 reads octal", "0377", 255),
            ("an 8 ends an octal's digits", "08", 0),
            ("0 alone", "0", 0),
            (
                "C's blanks skipped before the number (_wcstoul 0x008E8388)",
                " \t\n\u{b}\u{c}\r255",
                255,
            ),
            (
                "read as far as the digits go (the end pointer discarded, 0x004C09C5)",
                "255 rest",
                255,
            ),
            ("hex stops at a g", "0x1Fg", 31),
            ("decimal stops at a point", "12.9", 12),
            ("no digits is 0: empty", "", 0),
            ("no digits is 0: letters", "abc", 0),
            ("no digits is 0: a bare prefix", "0x", 0),
            ("no digits is 0: blanks", "   ", 0),
            ("a + taken", "+255", 255),
            ("a - negates modulo 2^32", "-1", u32::MAX),
            ("a - negates modulo 2^32: 255", "-255", 0xFFFF_FF01),
            ("a - negates hex", "-0x10", 0xFFFF_FFF0),
            ("a -0 stays 0", "-0", 0),
            ("negating u32::MAX modulo 2^32 yields 1", "-4294967295", 1),
            ("past 32 bits the greatest", "4294967296", u32::MAX),
            ("past 32 bits the greatest whatever the sign", "-4294967296", u32::MAX),
            ("far past 32 bits the greatest", "99999999999999999999999", u32::MAX),
            ("hex past 32 bits the greatest", "0x100000000", u32::MAX),
        ];
        for (case, text, want) in rows {
            assert_eq!(wcstoul(text), want, "{case}");
        }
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

    #[test]
    fn wcstol_reads_base_0_and_clamps_to_i32_bounds() {
        let rows: [(&str, i32); 23] = [
            ("", 0),
            ("   \t\n\u{b}\u{c}\r", 0),
            ("+", 0),
            ("-", 0),
            ("abc", 0),
            ("0x", 0),
            ("0xz", 0),
            (" \t\n\u{b}\u{c}\r-42rest", -42),
            ("+077", 63),
            ("08", 0),
            ("-010", -8),
            ("0x1Fg", 31),
            ("-0X10", -16),
            ("12.9", 12),
            ("2147483647", i32::MAX),
            ("2147483648", i32::MAX),
            ("-2147483648", i32::MIN),
            ("-2147483649", i32::MIN),
            ("0x7fffffff", i32::MAX),
            ("0x80000000", i32::MAX),
            ("-0x80000000", i32::MIN),
            ("-0x80000001", i32::MIN),
            ("99999999999999999999999", i32::MAX),
        ];
        for (text, want) in rows {
            assert_eq!(wcstol(text), want, "{text:?}");
        }
    }

    #[test]
    fn wcstod_f32_parses_prefixes_exponents_and_edge_cases() {
        let rows: [(&str, f32); 25] = [
            ("", 0.0),
            (" \t\n\u{b}\u{c}\r", 0.0),
            ("+", 0.0),
            ("-", 0.0),
            (".", 0.0),
            ("+.", 0.0),
            ("-.", 0.0),
            ("abc", 0.0),
            ("e5", 0.0),
            (".e5", 0.0),
            (" \t\n\u{b}\u{c}\r+3.5abc", 3.5),
            (".5", 0.5),
            ("5.", 5.0),
            ("-12.25", -12.25),
            ("1.5e2", 150.0),
            ("1.5E-2", 0.015),
            ("1.5d2", 150.0),
            ("-2.5D-1", -0.25),
            (".5d+2", 50.0),
            ("1.5e", 1.5),
            ("1.5e+", 1.5),
            ("1.5d-x", 1.5),
            ("1.2.3", 1.2),
            ("1e40", f32::INFINITY),
            ("-1e40", f32::NEG_INFINITY),
        ];
        for (text, want) in rows {
            assert_eq!(wcstod_f32(text), want, "{text:?}");
        }
        assert_eq!(wcstod_f32("-0.0").to_bits(), (-0.0f32).to_bits());
        let long = format!("0.{}1d152", "0".repeat(150));
        assert_eq!(wcstod_f32(&long), 10.0);
    }
}
