//! Formatting for the script VM's CRT-style float conversions.

use std::io::{Cursor, Write};

/// FloatToString's widest field (`CMP ECX,0x12 / JG` at 0x006691B4, the 0x12 set at 0x006691C1).
const FLOAT_TO_STRING_MAX_WIDTH: i32 = 18;

/// FloatToString's most decimals (`CMP EAX,0x9 / JG` at 0x006691CE, the 9 set at 0x006691DB).
const FLOAT_TO_STRING_MAX_DECIMALS: i32 = 9;

/// The significant digits the static CRT's `%f` takes of a double before it rounds to the precision asked: `_fltout2`
/// (0x009035F1) asks `$I10_OUTPUT` (0x009071FF) for 17 (under the CRT `__cftof_l` 0x008EF123 that `_vswprintf_p`
/// reaches through `ECString::Format` 0x004C3030); every digit past them prints as '0'.
const CRT_SIGNIFICANT_DIGITS: usize = 17;

/// The largest finite f32 has 39 whole digits. The rounded buffer also has room for a carry.
const MAX_WHOLE_DIGITS: usize = 39;
/// The scientific mantissa, decimal point, exponent marker, exponent sign and two exponent digits.
const SCIENTIFIC_CAPACITY: usize = CRT_SIGNIFICANT_DIGITS + 5;

/// The float the x87 answers an invalid operation with (0.0 / 0.0): the sign set and the quiet bit alone. Of the NaNs
/// it is the one `$I10_OUTPUT` (0x009071FF) names "1#IND" (the sign and the mantissa 0xC0000000, tested at 0x00907302).
const X87_INDEFINITE: u32 = 0xFFC0_0000;

/// `ScriptCommand::FLOATTOSTRING` (0x00669100): the width clamped to 0..=18 and the decimals to 0..=9
/// (0x006691B0-0x006691E0), put in the format `%{width}.{decimals:02}f` (0x00B0836C for a width under 10, 0x00B08384
/// else; `ECString::Format` at 0x00669201) and the float, widened to a double (0x0066921F), written by it (the second
/// Format, 0x00669228).
///
/// That `%f` is the exe's static CRT's (`__cftof_l` 0x008EF123 over `_fltout2` and `__fptostr` 0x00903479), not Rust's:
/// the value is cut to [`CRT_SIGNIFICANT_DIGITS`] significant digits, zeros after them, and rounded at the precision by
/// the next digit alone, 5 or more away from zero, so a tie (0.5 with no decimals, 0.125 with two) rounds up where Rust
/// rounds it to even. The sign is the double's sign bit, so a value that rounds to nothing keeps its '-'. Right-aligned
/// in the width with spaces (no '-' or '0' flag: a width of 0 is "%0.0Nf", the zero flag with no width, which pads
/// nothing).
///
/// An infinity and a NaN go the same way, their digits `$I10_OUTPUT`'s names for them (0x009071FF: "1#INF", "1#IND" for
/// [`X87_INDEFINITE`], "1#QNAN" for any other NaN), so the rounding raises a character of the name where the precision
/// cuts it before a letter: "1.#INF00" with six decimals, "1.#J" with two, "1.$" with one, "1" with none. "1#SNAN" is
/// not reached: the `FLD` of the float (0x00669218) quiets a signalling NaN before the CRT sees it.
///
/// Left: `$I10_OUTPUT`'s 80-bit arithmetic, which can put the 17th digit one off the exactly rounded one written here.
/// It shows only at a magnitude of 1e16 and more, where a script's float is no number a shipped script prints. The -638
/// for a push that fails (0x00669262): `Machine::push` cannot fail. The two format strings (0x006691E9), which spell
/// the same width in one or two digits. The wide strings' constructors and destructors (0x004C0D90, 0x004C0DB0).
pub(super) fn float_to_string(f: f32, width: i32, decimals: i32) -> String {
    let decimals = decimals.clamp(0, FLOAT_TO_STRING_MAX_DECIMALS) as usize;
    let width = width.clamp(0, FLOAT_TO_STRING_MAX_WIDTH) as usize;
    // `$I10_OUTPUT` (0x009071FF): the significant characters and the decimal point's place (decpt: how many of them
    // stand before it). A non-finite value's are its name's, the point after the '1' (`*fos = 1` at its 0x7FFF
    // exponent).
    let mut digits = [0; CRT_SIGNIFICANT_DIGITS];
    let (mantissa, mut decpt): (&[u8], i32) = if f.is_infinite() {
        (b"1#INF", 1)
    } else if f.to_bits() == X87_INDEFINITE {
        (b"1#IND", 1)
    } else if f.is_nan() {
        (b"1#QNAN", 1)
    } else if f == 0.0 {
        (b"0", 0)
    } else {
        let mut scientific = [0; SCIENTIFIC_CAPACITY];
        let mut writer = Cursor::new(scientific.as_mut_slice());
        write!(writer, "{:.*e}", CRT_SIGNIFICANT_DIGITS - 1, f64::from(f).abs()).expect("f32 scientific notation fits");
        let len = writer.position() as usize;
        let scientific = std::str::from_utf8(&scientific[..len]).expect("scientific notation is ASCII");
        let (mantissa, exponent) = scientific.split_once('e').expect("{:e} writes an exponent");
        digits[0] = mantissa.as_bytes()[0];
        digits[1..].copy_from_slice(&mantissa.as_bytes()[2..]);
        (
            &digits,
            exponent.parse::<i32>().expect("{:e}'s exponent is an integer") + 1,
        )
    };
    // `__fptostr`: the characters up to the precision's place, padded with '0', the last one raised by one where the
    // next is '5' or more (a '9' raised is '0' and carries).
    let kept = decpt + decimals as i32;
    let mut out = [b'0'; MAX_WHOLE_DIGITS + FLOAT_TO_STRING_MAX_DECIMALS as usize + 1];
    let count = kept.max(0) as usize;
    let copied = count.min(mantissa.len());
    out[..copied].copy_from_slice(&mantissa[..copied]);
    if kept >= 0 && mantissa.get(count).is_some_and(|&next| next >= b'5') {
        if let Some(last) = out[..count].iter().rposition(|&digit| digit != b'9') {
            out[last] += 1;
            out[last + 1..count].fill(b'0');
        } else {
            out[..count].fill(b'0');
            out[0] = b'1';
            decpt += 1;
        }
    }
    // `_cftof2`: the whole part ("0" for none), then the decimals, zeros before the first digit where decpt < 0.
    let whole_digits = decpt.max(1) as usize;
    let negative = f.is_sign_negative();
    let size = usize::from(negative) + whole_digits + usize::from(decimals > 0) + decimals;
    let mut text = String::with_capacity(width.max(size));
    text.extend(std::iter::repeat_n(' ', width.saturating_sub(size)));
    if negative {
        text.push('-');
    }
    if decpt <= 0 {
        text.push('0');
    } else {
        text.extend(out[..whole_digits].iter().copied().map(char::from));
    }
    if decimals > 0 {
        text.push('.');
        text.extend((decpt..decpt + decimals as i32).map(|i| if i < 0 { '0' } else { char::from(out[i as usize]) }));
    }
    text
}
