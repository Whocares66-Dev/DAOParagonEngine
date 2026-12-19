//! MSVC 2005 CRT integer parsers (`wcstol` 0x008E835F, `wcstoul` 0x008E8388) shared by the XML and text format
//! readers.

/// Skips leading C `isspace` ASCII bytes (`' '`, `'\t'`, `'\n'`, `'\v'`, `'\f'`, `'\r'`).
fn trim_c_spaces(mut b: &[u8]) -> &[u8] {
    while let [b' ' | b'\t' | b'\n' | 0x0B | 0x0C | 0x0D, rest @ ..] = b {
        b = rest;
    }
    b
}

/// Parses the sign, unsigned magnitude and u64-overflow flag of an integer as MSVC CRT `wcstoxl` reads it.
///
/// With `base == 0`, a `0x`/`0X` prefix selects hexadecimal, a leading `0` selects octal, and anything else selects
/// decimal. With `base == 16`, an optional `0x`/`0X` prefix is skipped. An invalid base (`1` or `> 36`) returns zero.
fn parse_integer(text: &str, base: u32) -> (bool, u64, bool) {
    if base == 1 || base > 36 {
        return (false, 0, false);
    }
    let b = trim_c_spaces(text.as_bytes());
    let (negative, rest) = match b {
        [b'-', tail @ ..] => (true, tail),
        [b'+', tail @ ..] => (false, tail),
        _ => (false, b),
    };
    let (radix, digits) = if base == 0 {
        match rest {
            [b'0', b'x' | b'X', after @ ..] => (16, after),
            [b'0', ..] => (8, rest),
            _ => (10, rest),
        }
    } else if base == 16 {
        match rest {
            [b'0', b'x' | b'X', after @ ..] => (16, after),
            _ => (16, rest),
        }
    } else {
        (base, rest)
    };
    let (mut value, mut overflow) = (0u64, false);
    for digit in digits.iter().map_while(|&c| (c as char).to_digit(radix)) {
        match value
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(u64::from(digit)))
        {
            Some(v) => value = v,
            None => overflow = true,
        }
    }
    (negative, value, overflow)
}

/// `wcstol` (0x008E835F): MSVC CRT 32-bit signed integer parse (`wcstol(text, NULL, base)`).
///
/// Skips leading ASCII C whitespace, reads an optional `+`/`-` sign, selects base `16`/`8`/`10` from the prefix when
/// `base == 0` (or uses explicit `base` in `2..=36`, accepting an optional `0x`/`0X` prefix for base `16`), reads as
/// far as valid digits go, returns `0` when no digits appear, and clamps overflow to `i32::MIN` / `i32::MAX`.
pub fn wcstol(text: &str, base: u32) -> i32 {
    let (negative, value, overflow) = parse_integer(text, base);
    if negative {
        if overflow || value > (1u64 << 31) {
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

/// `wcstoul` (0x008E8388): MSVC CRT 32-bit unsigned integer parse (`wcstoul(text, NULL, base)`).
///
/// Skips leading ASCII C whitespace, reads an optional `+`/`-` sign, selects base `16`/`8`/`10` from the prefix when
/// `base == 0` (or uses explicit `base` in `2..=36`, accepting an optional `0x`/`0X` prefix for base `16`), saturates
/// magnitudes past `u32::MAX` to `u32::MAX` regardless of sign, and wraps `-value` modulo `2^32` when in range.
pub fn wcstoul(text: &str, base: u32) -> u32 {
    let (negative, value, overflow) = parse_integer(text, base);
    if overflow || value > u64::from(u32::MAX) {
        u32::MAX
    } else if negative {
        (value as u32).wrapping_neg()
    } else {
        value as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcstol_handles_whitespace_signs_bases_and_clamping() {
        assert_eq!(wcstol(" \t\n\x0B\x0C\r42rest", 10), 42);
        assert_eq!(wcstol("+17", 10), 17);
        assert_eq!(wcstol("-17", 10), -17);
        assert_eq!(wcstol("-0", 10), 0);
        assert_eq!(wcstol("", 10), 0);
        assert_eq!(wcstol("   ", 0), 0);
        assert_eq!(wcstol("abc", 10), 0);
        assert_eq!(wcstol("0x", 0), 0);
        assert_eq!(wcstol("0x10", 0), 16);
        assert_eq!(wcstol("0XFF", 0), 255);
        assert_eq!(wcstol("-0x10", 0), -16);
        assert_eq!(wcstol("0x10", 16), 16);
        assert_eq!(wcstol("1F", 16), 31);
        assert_eq!(wcstol("010", 0), 8);
        assert_eq!(wcstol("08", 0), 0);
        assert_eq!(wcstol("010", 10), 10);
        assert_eq!(wcstol("1011", 2), 11);
        assert_eq!(wcstol("123", 1), 0);
        assert_eq!(wcstol("123", 37), 0);

        assert_eq!(wcstol("2147483647", 10), i32::MAX);
        assert_eq!(wcstol("2147483648", 10), i32::MAX);
        assert_eq!(wcstol("999999999999999999999999", 10), i32::MAX);
        assert_eq!(wcstol("-2147483648", 10), i32::MIN);
        assert_eq!(wcstol("-2147483649", 10), i32::MIN);
        assert_eq!(wcstol("-999999999999999999999999", 10), i32::MIN);
        assert_eq!(wcstol("0x80000000", 0), i32::MAX);
        assert_eq!(wcstol("-0x80000000", 0), i32::MIN);
    }

    #[test]
    fn wcstoul_handles_whitespace_signs_bases_and_saturation() {
        assert_eq!(wcstoul(" \t\n\x0B\x0C\r255tail", 0), 255);
        assert_eq!(wcstoul("+255", 0), 255);
        assert_eq!(wcstoul("0xff", 0), 255);
        assert_eq!(wcstoul("0XFF", 0), 255);
        assert_eq!(wcstoul("0xFFFFFFFF", 0), u32::MAX);
        assert_eq!(wcstoul("0x10", 16), 16);
        assert_eq!(wcstoul("0377", 0), 255);
        assert_eq!(wcstoul("08", 0), 0);
        assert_eq!(wcstoul("0", 0), 0);
        assert_eq!(wcstoul("-0", 0), 0);
        assert_eq!(wcstoul("", 0), 0);
        assert_eq!(wcstoul("0x", 0), 0);

        assert_eq!(wcstoul("-1", 10), u32::MAX);
        assert_eq!(wcstoul("-1", 0), u32::MAX);
        assert_eq!(wcstoul("-0x10", 0), 0xFFFF_FFF0);
        assert_eq!(wcstoul("-4294967295", 10), 1);

        assert_eq!(wcstoul("4294967295", 10), u32::MAX);
        assert_eq!(wcstoul("4294967296", 10), u32::MAX);
        assert_eq!(wcstoul("-4294967296", 10), u32::MAX);
        assert_eq!(wcstoul("0x100000000", 0), u32::MAX);
        assert_eq!(wcstoul("999999999999999999999999", 10), u32::MAX);
    }
}
