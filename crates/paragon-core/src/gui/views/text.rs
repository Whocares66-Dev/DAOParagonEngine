//! Text formatting for the GUI data tree.

use std::fmt::Write;

/// A float attribute's text, as the data tree answers a movie: `Attribute<float>::GetText` (0x005E6110, and the
/// instantiations' GetTextInto 0x005E60E0, 0x0073B340, GetText 0x0073B370) is `String::FromFloat` (0x00458520), a wide
/// `stringstream << float` at the C++ default (six significant digits, `%g`: `33.3333`, `1e+006`, no trailing zeros,
/// and an exponent only below 1e-4 or from 1e6).
pub fn number(n: f32) -> String {
    // The exe's stream operator formats through its statically linked Visual C++ CRT. Its float conversion
    // (0x009071FF) gives a non-finite the digits "1#INF", "1#QNAN", "1#SNAN" or, for the sign-set default NaN alone,
    // "1#IND" (0x00907302), which the `%g` writes as `1.#INF` and so on, and the sign as `-`. Its exponent
    // (`__cftoe2_l` 0x008EEA64) is the template "e+000" filled by digits, three of them: the flag that drops one
    // (0x00C3F99C) is read there and written nowhere in the exe.
    if !n.is_finite() {
        let sign = if n.is_sign_negative() { "-" } else { "" };
        // 0x009071FF's tests on the extended mantissa (the float's 23 bits under the integer bit, as the x87 holds it):
        // 0x80000000 alone is infinity, 0xC0000000 with the sign set the indefinite, the quiet bit 0x40000000 a QNAN.
        let mantissa = 0x8000_0000 | (n.to_bits() << 8);
        return if n.is_infinite() {
            format!("{sign}1.#INF")
        // 0x009071FF at 0x00907302: the sign set and the mantissa 0xC0000000 give "1#IND".
        } else if n.is_sign_negative() && mantissa == 0xC000_0000 {
            "-1.#IND".into()
        // 0x009071FF: the quiet bit 0x40000000 gives "1#QNAN", else "1#SNAN".
        } else if mantissa & 0x4000_0000 != 0 {
            format!("{sign}1.#QNAN")
        } else {
            format!("{sign}1.#SNAN")
        };
    }
    let n = f64::from(n);
    if n == 0.0 {
        return if n.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    // Six significant digits, then the exponent the rounding settled on decides the style.
    let mut text = String::with_capacity(16);
    write!(text, "{n:.5e}").expect("writing to a String cannot fail");
    let (mantissa, exp) = text.split_once('e').expect("scientific notation has an exponent");
    let exp: i32 = exp.parse().expect("an f32 exponent fits in i32");
    if (-4..6).contains(&exp) {
        text.clear();
        write!(text, "{n:.*}", (5 - exp) as usize).expect("writing to a String cannot fail");
        text.truncate(trimmed_decimal_len(&text));
    } else {
        let len = trimmed_decimal_len(mantissa);
        text.truncate(len);
        write!(text, "e{}{:03}", if exp < 0 { '-' } else { '+' }, exp.abs()).expect("writing to a String cannot fail");
    }
    text
}

fn trimmed_decimal_len(text: &str) -> usize {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').len()
    } else {
        text.len()
    }
}

pub(super) fn flag(value: bool) -> String {
    String::from(if value { "1" } else { "0" })
}
