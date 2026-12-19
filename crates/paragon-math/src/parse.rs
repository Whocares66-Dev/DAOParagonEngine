//! MSVC 2005 CRT numeric parsers (`wcstol`, `atol`, `wcstoul`, `wcstod_f32`) used by scripting,
//! audio, and rendering.

/// Skips leading C `isspace` ASCII bytes (`' '`, `'\t'`, `'\n'`, `'\v'`, `'\f'`, `'\r'`).
fn trim_c_spaces(mut b: &[u8]) -> &[u8] {
    while let [b' ' | b'\t' | b'\n' | 0x0b | 0x0c | 0x0d, rest @ ..] = b {
        b = rest;
    }
    b
}

/// The base `atol` (0x008E53AC) passes the CRT's `strtol` (0x008E53AC pushes 0xA).
const ATOL_BASE: u32 = 10;

/// `wcstol(s, &end, 0)`, which `ForScript_StringToInt` (0x004C0950) is, for StringToInt and HexStringToInt alike (one
/// handler, 0x0064F510): blanks, a sign, the base from the prefix, read as far as digits go; 0 for none, the type's end
/// where it overflows (a 32-bit `long`). Nothing reports a parse error.
pub fn wcstol(s: &str) -> i32 {
    paragon_formats::crt::wcstol(s, 0)
}

/// `atol` (0x008E53AC, the `atoi` the exe's GUI commands call): `strtol(s, NULL, 10)` (0x008E5CAC): blanks, a sign,
/// decimal digits as far as they go; 0 for none, the type's end where it overflows (a 32-bit `long`).
pub fn atol(s: &str) -> i32 {
    paragon_formats::crt::wcstol(s, ATOL_BASE)
}

/// `wcstoul(s, &end, 0)`, which `String::WideToLong` (0x004C0990) is: as `wcstol` but unsigned: past the end
/// `u32::MAX`, and a minus sign negates the value modulo 2^32 (the CRT's).
pub fn wcstoul(s: &str) -> u32 {
    paragon_formats::crt::wcstoul(s, 0)
}

/// `ForScript_StringToFloat` (0x004C09D0): the CRT's `wcstod` (0x008E84B5) of the string, narrowed to a float (read
/// here straight to the float). Blanks, a sign, digits with a point and an `e`, `E`, `d` or `D` exponent (the CRT's,
/// 0x0064F82B) are read as far as they go; no digits gives 0, trailing junk is ignored, the C locale's point.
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
        None => s[..end].parse::<f32>(),
        Some(exp) if end <= 128 => {
            let mut buf = [0u8; 128];
            buf[..end].copy_from_slice(&b[..end]);
            buf[exp] = b'e';
            std::str::from_utf8(&buf[..end]).unwrap_or("").parse::<f32>()
        }
        Some(_) => s[..end].replace(['d', 'D'], "e").parse::<f32>(),
    };
    parsed.unwrap_or(0.0)
}

/// The set most of `ECString::Trim`'s callers pass (the wide string at 0x00ADEE0C: a space and a tab).
pub const SPACE_AND_TAB: [char; 2] = [' ', '\t'];

/// `ECBase::ECString::Trim` (0x004C3310): the text from its first character not in `chars` through its last one, as
/// `CheckedSubstring` (0x004C3250) cuts it from `find_first_not_of` for `find_last_not_of - first + 1`. A text of
/// nothing but `chars`, the empty one among them, finds no first (`npos`), an offset past the text's size, for which
/// `CheckedSubstring` gives the empty string: so does this.
pub fn trim<'a>(text: &'a str, chars: &[char]) -> &'a str {
    text.trim_matches(chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_parsers_delegate_to_crt_semantics() {
        assert_eq!(wcstol(" \t0x10rest"), 16);
        assert_eq!(wcstol("010"), 8);
        assert_eq!(wcstol("-2147483649"), i32::MIN);
        assert_eq!(wcstol("2147483648"), i32::MAX);

        assert_eq!(atol("  010"), 10);
        assert_eq!(atol("0x10"), 0);
        assert_eq!(atol("-42abc"), -42);
        assert_eq!(atol("999999999999"), i32::MAX);

        assert_eq!(wcstoul("0xFF"), 255);
        assert_eq!(wcstoul("-1"), u32::MAX);
        assert_eq!(wcstoul("0x100000000"), u32::MAX);
    }
}
