//! Script functions of maths, vectors and strings (dev/plan.md, workstream 3): pure functions
//! of their arguments, by their script.ldf numbers. Angles are in degrees (NWN's; Dragon Age's
//! not read).

use crate::math::Vec3;
use crate::math::angle::RADIANS_PER_DEGREE;
use crate::scripting::commands::{
    // The exe's pi/180 (double 0x00AF14C0, a little short of the true value) and 180/pi (0x00AF0E50).
    // FeetToMeters's command id, from script.ldf (handler ScriptCommand::FEETTOMETERS 0x0064FD70; registered by the PUSH at 0x006758FE, its immediate at 0x006758FF).
    ABS,
    ACOS,
    ANGLE_TO_VECTOR,
    ASIN,
    ATAN,
    CHAR_TO_INT,
    COS,
    EC_SPLIT_STRING,
    FABS,
    FEET_TO_METERS,
    FIND_SUB_STRING,
    GET_DISTANCE_BETWEEN_LOCATIONS,
    GET_VECTOR_MAGNITUDE,
    GET_VECTOR_NORMALIZE,
    HEX_STRING_TO_INT,
    INSERT_STRING,
    INT_TO_CHAR,
    INT_TO_HEX_STRING,
    IS_VECTOR_EMPTY,
    LOG,
    OBJECT_TO_STRING,
    POW,
    PRINT_RESOURCE,
    RESOURCE_TO_STRING,
    SIN,
    SQRT,
    STRING_LEFT,
    STRING_LOWER_CASE,
    STRING_RIGHT,
    STRING_TO_FLOAT,
    STRING_TO_VECTOR,
    STRING_UPPER_CASE,
    SUB_STRING,
    TAN,
    VECTOR_TO_ANGLE,
    VECTOR_TO_STRING,
    YARDS_TO_METERS,
};
use std::sync::Arc;

use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

fn text(s: impl Into<Arc<str>>) -> Value {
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
fn string_right(s: &str, n: i32) -> String {
    let u = units(s);
    let n = unsigned(n).min(u.len());
    from_units(&u[u.len() - n..])
}

/// `StringLeft` (0x00650170): the first `min(n, len)` units, `n` unsigned.
fn string_left(s: &str, n: i32) -> String {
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
fn sub_string(s: &str, start: i32, count: i32) -> String {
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
fn find_sub_string(s: &str, sub: &str, start: i32) -> i32 {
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

impl Functions<'_> {
    pub(crate) fn string_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // abs 0x0064EB80: (x ^ x>>31) - x>>31, so abs(i32::MIN) wraps.
            ABS => {
                let i = m.pop_int()?;
                m.push(Value::Int(i.wrapping_abs()));
            }
            27..=LOG | SQRT | FEET_TO_METERS | YARDS_TO_METERS => {
                let f = m.pop_float()?;
                // fabs 0x0064EBD0, cos 0x0064EC30, sin 0x0064EC90, tan 0x0064ECF0, acos 0x0064ED50 (radians, no
                // conversion); asin 0x0064EDB0 and atan 0x0064EE20 take the argument times pi/180 (k, 0x00AF14C0, though
                // script.ldf says radians), their results in radians; log 0x0064EE90 and sqrt 0x0064EFA0 answer 0.0 unless
                // the argument is greater than 0 (a NaN too). The x87 works in double and the result is stored as a float.
                let d = f64::from(f);
                let (k, positive) = (RADIANS_PER_DEGREE, f > 0.0);
                m.push(Value::Float(match command {
                    FABS => f.abs(),
                    // cos 0x0064EC30: the float is loaded onto the x87 (`FLD float` at 0x0064EC51), `_CIcos` takes its
                    // cosine in double, and the result is rounded once to a float (`FSTP float` at 0x0064EC59).
                    COS => d.cos() as f32,
                    // sin 0x0064EC90: the float is loaded onto the x87 (`FLD float` at 0x0064ECB1), `_CIsin` takes its
                    // sine in double, and the result is rounded once to a float (`FSTP float` at 0x0064ECB9).
                    SIN => d.sin() as f32,
                    // tan 0x0064ECF0: the float is loaded onto the x87 (`FLD float` at 0x0064ED11), `_CItan` takes its
                    // tangent in double, and the result is rounded once to a float (`FSTP float` at 0x0064ED19).
                    TAN => d.tan() as f32,
                    // acos 0x0064ED50: the float is loaded onto the x87 (`FLD float` at 0x0064ED71), `_CIacos` takes its
                    // arc cosine in double, and the result is rounded once to a float (`FSTP float` at 0x0064ED79).
                    ACOS => d.acos() as f32,
                    ASIN => (f64::from((d * k) as f32)).asin() as f32,
                    ATAN => (f64::from((d * k) as f32)).atan() as f32,
                    // log 0x0064EE90: `FCOM` of the argument against 0 and `TEST AH,0x41` (0x0064EEC1) skip the log when
                    // C0 or C3 is set, for less, equal or a NaN; `_CIlog` (0x008E33E0) takes the natural log in double and
                    // the result is rounded once to a float (`FSTP float` at 0x0064EECB).
                    LOG => {
                        if positive {
                            d.ln() as f32
                        } else {
                            0.0
                        }
                    }
                    SQRT => {
                        if positive {
                            f.sqrt()
                        } else {
                            0.0
                        }
                    }
                    // FeetToMeters 0x0064FD70 (0.3048 as a float) and YardsToMeters 0x0064FDD0, whose factor is 0.9114: the
                    // exe's error, as script.ldf's.
                    // The product is made in double (`FMUL qword ptr` at 0x0064FD95 and 0x0064FDF5) and rounded once to a float.
                    // FeetToMeters 0x0064FD70.
                    FEET_TO_METERS => (d * 0.3048) as f32,
                    // YardsToMeters 0x0064FDD0.
                    _ => (d * 0.9114) as f32,
                }));
            }
            POW => {
                let f = m.pop_float()?;
                let e = m.pop_float()?;
                // pow 0x0064EF00: a zero base to a negative exponent is 0.0, not infinity; the rest is the CRT's.
                // The test is `FCOM` of the exponent against 0 and `TEST AH,1` (0x0064EF4D): C0 is set for a NaN as for less,
                // so a NaN exponent answers 0.0 too. A NaN base fails the zero test (`FUCOM`, `TEST AH,0x44 / JP` at
                // 0x0064EF44) and goes to the CRT. `_CIpow` (0x0064EF60) raises the base, ST1 after the `FXCH`, to the exponent
                // in double, and the result is rounded once to a float (`FSTP float` at 0x0064EF65).
                m.push(Value::Float(if f == 0.0 && (e.is_nan() || e < 0.0) {
                    0.0
                } else {
                    f64::from(f).powf(f64::from(e)) as f32
                }));
            }
            // GetDistanceBetweenLocations 0x00655B70: the 3D distance when both areas' ids are equal, else -1.0.
            GET_DISTANCE_BETWEEN_LOCATIONS => {
                let a = self.pop_location(m)?;
                let b = self.pop_location(m)?;
                let d = a.position.distance(b.position);
                m.push(Value::Float(if a.area == b.area { d } else { -1.0 }));
            }
            // IsVectorEmpty 0x0064F010: each component exactly 0.0, no tolerance.
            IS_VECTOR_EMPTY => {
                let v = m.pop_vector()?;
                m.push(Value::Int((v == Vec3::ZERO).into()));
            }
            // GetVectorMagnitude 0x0064F120.
            GET_VECTOR_MAGNITUDE => {
                let v = m.pop_vector()?;
                m.push(Value::Float(v.length()));
            }
            GET_VECTOR_NORMALIZE => {
                let v = m.pop_vector()?;
                // GetVectorNormalize 0x0064F1B0 normalizes only when x, y and z are ALL non-zero (the exe's test is
                // `!= 0` on each, so (3, 4, 0) answers the zero vector); the normalize is 0x00451A30.
                m.push_vector(if v.x == 0.0 || v.y == 0.0 || v.z == 0.0 {
                    Vec3::ZERO
                } else {
                    v.normalized()
                });
            }
            ANGLE_TO_VECTOR => {
                // AngleToVector 0x0064F260: a' = -angle * k (degrees), the vector (sin a', cos a', 0): 0 degrees is +Y
                // and 90 is -X, counter-clockwise.
                // The product is stored to a float before `FSINCOS` (`FSTP dword ptr` at 0x0064F2B4), so the angle is rounded to f32.
                let a = f64::from((-f64::from(m.pop_float()?) * RADIANS_PER_DEGREE) as f32);
                m.push_vector(Vec3::new(a.sin() as f32, a.cos() as f32, 0.0));
            }
            VECTOR_TO_ANGLE => {
                let v = m.pop_vector()?;
                // VectorToAngle 0x0064F310: `Vector3::ToAngle` (CALL 0x004EE570 at 0x0064F362) of the normalized vector
                // (CALL 0x00451A30 at 0x0064F350), 0 degrees being +Y; the range is (-180, 180], not 0..360.
                m.push(Value::Float(v.normalized().to_angle()));
            }
            // StringToFloat 0x0064F7C0: handler (DAOLib dev/script_commands)
            STRING_TO_FLOAT => {
                let s = m.pop_string()?;
                m.push(Value::Float(wcstod_f32(&s)));
            }
            OBJECT_TO_STRING => {
                // ObjectToString 0x0064F890: "%d" of the raw id, the object not looked up (OBJECT_INVALID is -1).
                let o = m.pop_object()?;
                m.push(text(if o == OBJECT_INVALID { -1 } else { o as i32 }.to_string()));
            }
            VECTOR_TO_STRING => {
                // VectorToString 0x0064F9D0: "%f %f %f", six decimals each.
                let v = m.pop_vector()?;
                // "%f %f %f" of the three floats widened to double, the CRT's %f (`msvc_fixed`).
                let [x, y, z] = v.to_array().map(msvc_fixed); // 0x0064FA6F
                m.push(text(format!("{x} {y} {z}")));
            }
            STRING_TO_VECTOR => {
                // StringToVector 0x0064FAD0 always pushes (0, 0, 0): the exe's handler formats into the popped string with
                // printf where it meant scanf, and pushes its untouched zero vector (DAOLib conversions.md). Kept.
                m.pop_string()?;
                m.push_vector(Vec3::ZERO);
            }
            EC_SPLIT_STRING => {
                // ECSplitString (COMMAND_SPLITSTRING 0x00672EA0): pops the string and splits it at ',' (the delimiter at
                // 0x00AE8300) with ECString::Split 0x004C4C20, which keeps no empty piece, into a vector that is then never
                // used: the array pushed is built from a fresh empty vector, so vanilla answers an empty string[] whatever
                // the string. Kept (no shipped script calls it).
                m.pop_string()?;
                m.push(Value::array(STRINGS, Vec::new()));
            }
            // IntToHexString 0x0064FBC0: handler (DAOLib dev/script_commands)
            INT_TO_HEX_STRING => {
                let i = m.pop_int()?;
                m.push(text(format!("0x{:08x}", i as u32)));
            }
            HEX_STRING_TO_INT => {
                // HexStringToInt shares StringToInt's handler (0x0064F510): wcstol with base 0, so a string
                // without "0x" is read as decimal.
                let s = m.pop_string()?;
                m.push(Value::Int(wcstol(&s)));
            }
            CHAR_TO_INT => {
                let s = m.pop_string()?;
                // CharToInt 0x006692A0: the first UTF-16 unit, zero-extended (0 for the empty string).
                m.push(Value::Int(s.encode_utf16().next().map_or(0, i32::from)));
            }
            INT_TO_CHAR => {
                let i = m.pop_int()?;
                // IntToChar 0x0064FCA0: the DECIMAL text of the int's low byte, sign-extended ("%ld" of a char), not a
                // character: IntToChar(65) is "65", (200) is "-56".
                m.push(text((i as i8).to_string()));
            }
            // StringUpperCase 0x0064FE30, StringLowerCase 0x0064FF30: handler (DAOLib dev/script_commands)
            STRING_UPPER_CASE | STRING_LOWER_CASE => {
                // ForScript_StringUpperCase (0x004C38E0) and LowerCase (0x004C3A50): the ASCII letters only, unit by
                // unit; no locale (strings.md).
                let s = m.pop_string()?;
                m.push(text(if command == STRING_UPPER_CASE {
                    s.to_ascii_uppercase()
                } else {
                    s.to_ascii_lowercase()
                }));
            }
            STRING_RIGHT | STRING_LEFT => {
                let s = m.pop_string()?;
                let n = m.pop_int()?;
                m.push(text(if command == STRING_LEFT {
                    string_left(&s, n)
                } else {
                    string_right(&s, n)
                }));
            }
            // InsertString 0x006502B0: handler (DAOLib dev/script_commands)
            INSERT_STRING => {
                let dest = m.pop_string()?;
                let s = m.pop_string()?;
                let at = m.pop_int()?;
                m.push(text(insert_string(&dest, &s, at)));
            }
            SUB_STRING => {
                let s = m.pop_string()?;
                let start = m.pop_int()?;
                let count = m.pop_int()?;
                m.push(text(sub_string(&s, start, count)));
            }
            FIND_SUB_STRING => {
                let s = m.pop_string()?;
                let sub = m.pop_string()?;
                let start = m.pop_int()?;
                m.push(Value::Int(find_sub_string(&s, &sub, start)));
            }
            // ResourceToString 0x00655E90: handler (DAOLib dev/script_commands)
            RESOURCE_TO_STRING => {
                let r = m.stack_pop_resource()?; // StackPopResource, 0x00655EE7
                m.push(text(r));
            }
            // PrintResource 0x00653650: handler (DAOLib dev/script_commands)
            PRINT_RESOURCE => {
                let r = m.stack_pop_resource()?; // StackPopResource, 0x0065369A
                m.pop_int()?;
                self.log.push(r.to_string());
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        26..=LOG | SQRT | FEET_TO_METERS | YARDS_TO_METERS => 1,
        POW | GET_DISTANCE_BETWEEN_LOCATIONS => 2,
        IS_VECTOR_EMPTY | GET_VECTOR_MAGNITUDE | GET_VECTOR_NORMALIZE | ANGLE_TO_VECTOR | VECTOR_TO_ANGLE
        | STRING_TO_FLOAT | OBJECT_TO_STRING | VECTOR_TO_STRING | STRING_TO_VECTOR | INT_TO_HEX_STRING
        | HEX_STRING_TO_INT | CHAR_TO_INT | INT_TO_CHAR | STRING_UPPER_CASE | STRING_LOWER_CASE
        | RESOURCE_TO_STRING | EC_SPLIT_STRING => 1,
        STRING_RIGHT | STRING_LEFT | PRINT_RESOURCE => 2,
        101..=FIND_SUB_STRING => 3,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::commands::{
        ANGLE_TO_VECTOR, EC_SPLIT_STRING, HEX_STRING_TO_INT, POW, STRING_LOWER_CASE, STRING_TO_FLOAT, STRING_TO_VECTOR,
        STRING_UPPER_CASE, VECTOR_TO_ANGLE, VECTOR_TO_STRING,
    };
    use crate::scripting::machine::{Op, Script};
    use crate::world::World;

    fn run(ops: Vec<Op>) -> Vec<Value> {
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        machine.stack().to_vec()
    }

    fn s(t: &str) -> Op {
        Op::Const(text(t))
    }

    /// ObjectToString 0x0064F890 of one object cell: the string it pushes.
    fn object_to_string(id: u32) -> Value {
        let act = Op::Action {
            command: OBJECT_TO_STRING,
            args: 1,
        };
        run(vec![Op::Const(Value::Object(id)), act, Op::Retn]).pop().unwrap()
    }

    /// ObjectToString 0x0064F890 formats the raw id with "%d" (0x00AEA900) and does not look the object up: an id that
    /// names no object in the world is formatted all the same.
    #[test]
    fn object_to_string_formats_the_raw_id_without_a_lookup() {
        assert_eq!(object_to_string(12345), text("12345"));
        assert_eq!(object_to_string(0x7F00_0001), text("2130706433"));
    }

    /// "%d" reads the id as signed: OBJECT_INVALID is "-1", and an id with its top bit set is negative.
    #[test]
    fn object_to_string_reads_the_id_as_a_signed_int() {
        assert_eq!(object_to_string(OBJECT_INVALID), text("-1"));
        assert_eq!(object_to_string(0x8000_0000), text("-2147483648"));
        assert_eq!(object_to_string(0xFFFF_FFFE), text("-2"));
    }

    /// Plain decimal: no padding, sign or prefix for an id below 0x80000000.
    #[test]
    fn object_to_string_is_plain_decimal() {
        assert_eq!(object_to_string(0), text("0"));
        assert_eq!(object_to_string(7), text("7"));
        assert_eq!(object_to_string(0x7FFF_FFFF), text("2147483647"));
    }

    /// A cell that is not an object fails StackPopObject 0x00A2F6D0, and the command with it (-639): no string is pushed.
    #[test]
    fn object_to_string_fails_without_an_object_and_pushes_nothing() {
        for cell in [Value::Int(5), Value::Float(5.0)] {
            let mut world = World::default();
            let act = Op::Action {
                command: OBJECT_TO_STRING,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(cell), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::String(_))));
        }
    }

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

    /// The math commands keep the exe's quirks scripts were written against: sqrt and log answer 0.0 off their
    /// domain, a zero base to a negative power is 0.0, and the angle commands run counter-clockwise from +Y
    /// (AngleToVector 0x0064F260, VectorToAngle 0x0064F310).
    #[test]
    fn math_commands_follow_the_exe_not_script_ldf() {
        let f = |c: u16, x: f32| match run(vec![
            Op::Const(Value::Float(x)),
            Op::Action { command: c, args: 1 },
            Op::Retn,
        ])[..]
        {
            [Value::Float(r)] => r,
            _ => panic!(),
        };
        assert_eq!(f(36, -4.0), 0.0);
        assert_eq!(f(36, 9.0), 3.0);
        assert_eq!(f(34, 0.0), 0.0);
        // asin multiplies by pi/180 first.
        assert!((f(32, 1.0) - 0.017_454_2).abs() < 1e-6);
        let v = run(vec![
            Op::Const(Value::Float(90.0)),
            Op::Action {
                command: ANGLE_TO_VECTOR,
                args: 1,
            },
            Op::Retn,
        ]);
        let Value::Float(x) = v[0] else { panic!() };
        assert!((x + 1.0).abs() < 1e-6, "90 degrees points along -X: {v:?}");
        let g = |x: f32, y: f32| {
            let stack = run(vec![
                Op::Const(Value::Float(x)),
                Op::Const(Value::Float(y)),
                Op::Const(Value::Float(0.0)),
                Op::Action {
                    command: VECTOR_TO_ANGLE,
                    args: 1,
                },
                Op::Retn,
            ]);
            match stack.last() {
                Some(Value::Float(a)) => *a,
                _ => panic!("{stack:?}"),
            }
        };
        assert!((g(-1.0, 0.0) - 90.0).abs() < 1e-3);
        assert!((g(0.0, -1.0).abs() - 180.0).abs() < 1e-3);
    }

    /// StringToVector (0x0064FAD0) answers the zero vector whatever the string (a bug of the exe's, kept), and
    /// VectorToString (0x0064F9D0) writes six decimals.
    #[test]
    fn string_to_vector_is_always_zero_and_vector_to_string_has_six_decimals() {
        let stack = run(vec![
            s("1 2.5 -3"),
            Op::Action {
                command: STRING_TO_VECTOR,
                args: 1,
            },
            Op::Action {
                command: VECTOR_TO_STRING,
                args: 1,
            },
            Op::Retn,
        ]);
        assert_eq!(stack, [text("0.000000 0.000000 0.000000")]);
    }

    /// VectorToString 0x0064F9D0 of a vector pushed x first: the one string it pushes.
    fn vector_to_string(x: f32, y: f32, z: f32) -> String {
        let stack = run(vec![
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(y)),
            Op::Const(Value::Float(z)),
            Op::Action {
                command: VECTOR_TO_STRING,
                args: 1,
            },
            Op::Retn,
        ]);
        match stack.as_slice() {
            [Value::String(s)] => s.to_string(),
            other => panic!("{other:?}"),
        }
    }

    /// StackPopVector 0x00A2F460 takes z, y, x off the stack; "%f %f %f" (0x00AF7090) writes x, y, z in that order, one
    /// space apart, and the vector's three cells are replaced by the one string.
    #[test]
    fn vector_to_string_writes_x_y_z_one_space_apart() {
        assert_eq!(vector_to_string(1.0, 2.0, 3.0), "1.000000 2.000000 3.000000");
        assert_eq!(vector_to_string(-4.0, 0.0, 7.0), "-4.000000 0.000000 7.000000");
    }

    /// %f of the float widened to double: six decimals, the float's exact value rounded there.
    #[test]
    fn vector_to_string_writes_six_decimals_of_the_widened_float() {
        assert_eq!(
            vector_to_string(0.5, 0.1, 123_456.79),
            "0.500000 0.100000 123456.789063"
        );
        assert_eq!(
            vector_to_string(1e-7, 1e10, -2.5),
            "0.000000 10000000000.000000 -2.500000"
        );
    }

    /// The MSVC CRT rounds a tie at the sixth decimal away from zero (Rust's formatting rounds it to even).
    #[test]
    fn vector_to_string_rounds_a_tie_away_from_zero() {
        assert_eq!(
            vector_to_string(0.0078125, 0.0234375, -0.0078125),
            "0.007813 0.023438 -0.007813"
        );
    }

    /// The sign of a negative zero is written.
    #[test]
    fn vector_to_string_keeps_the_sign_of_negative_zero() {
        assert_eq!(vector_to_string(-0.0, 0.0, -0.0), "-0.000000 0.000000 -0.000000");
    }

    /// Values that are not finite are written in the MSVC CRT's words: infinity, the default NaN (0xFFC00000) as the
    /// indefinite, any other quiet NaN with its sign.
    #[test]
    fn vector_to_string_writes_non_finite_values_as_the_crt_does() {
        assert_eq!(
            vector_to_string(f32::INFINITY, f32::NEG_INFINITY, f32::from_bits(0xFFC0_0000)),
            "1.#INF00 -1.#INF00 -1.#IND00"
        );
        assert_eq!(
            vector_to_string(f32::from_bits(0x7FC0_0000), f32::from_bits(0xFFC0_0001), 0.0),
            "1.#QNAN0 -1.#QNAN0 0.000000"
        );
    }

    /// A top cell that is not a float fails StackPopVector 0x00A2F460, and the command with it (-639 at 0x0064FA48): no
    /// string is pushed.
    #[test]
    fn vector_to_string_fails_without_a_vector_and_pushes_nothing() {
        for top in [Value::Int(3), Value::Object(7)] {
            let mut world = World::default();
            let ops = vec![
                Op::Const(Value::Float(1.0)),
                Op::Const(Value::Float(2.0)),
                Op::Const(top),
                Op::Action {
                    command: VECTOR_TO_STRING,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    /// StringToVector 0x0064FAD0 of one string cell, under a marker int: the whole stack after it.
    fn string_to_vector(t: &str) -> Vec<Value> {
        let act = Op::Action {
            command: STRING_TO_VECTOR,
            args: 1,
        };
        run(vec![Op::Const(Value::Int(9)), s(t), act, Op::Retn])
    }

    /// The string's cell is replaced by the vector's three float cells, x first; what lay below is untouched.
    #[test]
    fn string_to_vector_replaces_the_string_with_three_float_cells() {
        let stack = string_to_vector("");
        assert_eq!(stack.len(), 4, "{stack:?}");
        assert_eq!(stack[0], Value::Int(9));
        assert!(stack[1..].iter().all(|v| matches!(v, Value::Float(_))), "{stack:?}");
    }

    /// The exe formats into the string with printf ("%f %f %f", Format 0x004C3030 at 0x0064FB68) where it meant scanf,
    /// so the string is never read: the vector is (0, 0, 0) whatever it holds.
    #[test]
    fn string_to_vector_is_the_zero_vector_whatever_the_string() {
        let zero = [Value::Int(9), Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)];
        for t in ["1 2 3", "1.5 -2.25 300", "0.000000 1.000000 2.000000", "  7", "abc", ""] {
            assert_eq!(string_to_vector(t), zero, "{t:?}");
        }
    }

    /// A top cell that is not a string fails StackPopString 0x00A2F4C0, a resource's 0x60 tag too, and the command with
    /// it (-639 at 0x0064FB48): no vector is pushed.
    #[test]
    fn string_to_vector_fails_without_a_string_and_pushes_no_vector() {
        let tops = [Value::Resource("1 2 3".into()), Value::Int(1), Value::Float(1.0)];
        for top in tops {
            let mut world = World::default();
            let act = Op::Action {
                command: STRING_TO_VECTOR,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(top), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(machine.stack().len() <= 1, "{:?}", machine.stack());
            assert!(!machine.stack().contains(&Value::Float(0.0)), "{:?}", machine.stack());
        }
    }

    /// IntToHexString 0x0064FBC0 of one int cell, under a marker int: the whole stack after it.
    fn int_to_hex_string_stack(i: i32) -> Vec<Value> {
        let act = Op::Action {
            command: INT_TO_HEX_STRING,
            args: 1,
        };
        run(vec![Op::Const(Value::Int(9)), Op::Const(Value::Int(i)), act, Op::Retn])
    }

    fn int_to_hex_string(i: i32) -> Value {
        int_to_hex_string_stack(i).pop().unwrap()
    }

    /// The int's cell is replaced by one string, "0x" and the hex ("0x%08x" at 0x00B07D88); what lay below is untouched.
    #[test]
    fn int_to_hex_string_replaces_the_int_with_0x_and_its_hex() {
        assert_eq!(
            int_to_hex_string_stack(0x1234_5678),
            [Value::Int(9), text("0x12345678")]
        );
    }

    /// %08x pads with zeros to eight digits.
    #[test]
    fn int_to_hex_string_pads_to_eight_digits() {
        assert_eq!(int_to_hex_string(0), text("0x00000000"));
        assert_eq!(int_to_hex_string(255), text("0x000000ff"));
        assert_eq!(int_to_hex_string(0x10_0000), text("0x00100000"));
    }

    /// %x writes lowercase digits.
    #[test]
    fn int_to_hex_string_writes_lowercase_digits() {
        assert_eq!(int_to_hex_string(0xAB_CDEF), text("0x00abcdef"));
        assert_eq!(int_to_hex_string(0x7FFF_FFFF), text("0x7fffffff"));
    }

    /// %x reads the int as unsigned: a negative int is its 32 bits, no sign.
    #[test]
    fn int_to_hex_string_writes_a_negative_int_as_its_bits() {
        assert_eq!(int_to_hex_string(-1), text("0xffffffff"));
        assert_eq!(int_to_hex_string(i32::MIN), text("0x80000000"));
        assert_eq!(int_to_hex_string(-256), text("0xffffff00"));
    }

    /// A top cell that is not an int fails StackPopInteger 0x00A2F3C0, and the command with it (-639 at 0x0064FC24): no
    /// string is pushed.
    #[test]
    fn int_to_hex_string_fails_without_an_int_and_pushes_no_string() {
        for top in [Value::Float(1.0), Value::Object(1)] {
            let mut world = World::default();
            let act = Op::Action {
                command: INT_TO_HEX_STRING,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(top), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    /// IntToChar 0x0064FCA0 of one int cell, under a marker int: the whole stack after it.
    fn int_to_char_stack(i: i32) -> Vec<Value> {
        let act = Op::Action {
            command: INT_TO_CHAR,
            args: 1,
        };
        run(vec![Op::Const(Value::Int(9)), Op::Const(Value::Int(i)), act, Op::Retn])
    }

    fn int_to_char(i: i32) -> Value {
        int_to_char_stack(i).pop().unwrap()
    }

    /// The int's cell is replaced by one string holding the number's digits, not the character of that code.
    #[test]
    fn int_to_char_writes_the_number_not_a_character() {
        assert_eq!(int_to_char_stack(65), [Value::Int(9), text("65")]);
        assert_eq!(int_to_char(97), text("97"));
    }

    /// Only the low byte is read (`MOVSX ECX, byte ptr` at 0x0064FD0B): the bits above it are dropped.
    #[test]
    fn int_to_char_reads_only_the_low_byte() {
        assert_eq!(int_to_char(0x141), text("65"));
        assert_eq!(int_to_char(256), text("0"));
        assert_eq!(int_to_char(0x7FFF_FF05), text("5"));
    }

    /// The low byte is sign-extended: 0x80 to 0xFF are negative.
    #[test]
    fn int_to_char_sign_extends_the_low_byte() {
        assert_eq!(int_to_char(200), text("-56"));
        assert_eq!(int_to_char(255), text("-1"));
        assert_eq!(int_to_char(128), text("-128"));
        assert_eq!(int_to_char(-1), text("-1"));
        assert_eq!(int_to_char(i32::MIN), text("0"));
    }

    /// ForScript_IntToString 0x004C2B10 writes plain signed decimal: no padding, no '+'.
    #[test]
    fn int_to_char_writes_plain_signed_decimal() {
        assert_eq!(int_to_char(0), text("0"));
        assert_eq!(int_to_char(7), text("7"));
        assert_eq!(int_to_char(127), text("127"));
    }

    /// A top cell that is not an int fails StackPopInteger 0x00A2F3C0, and the command with it (-639 at 0x0064FD04): no
    /// string is pushed.
    #[test]
    fn int_to_char_fails_without_an_int_and_pushes_no_string() {
        for top in [Value::Float(65.0), Value::Object(65)] {
            let mut world = World::default();
            let act = Op::Action {
                command: INT_TO_CHAR,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(top), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    /// CharToInt 0x006692A0 of one string cell, under a marker int: the whole stack after it.
    fn char_to_int_stack(t: &str) -> Vec<Value> {
        let act = Op::Action {
            command: CHAR_TO_INT,
            args: 1,
        };
        run(vec![Op::Const(Value::Int(9)), s(t), act, Op::Retn])
    }

    fn char_to_int(t: &str) -> i32 {
        match char_to_int_stack(t).pop() {
            Some(Value::Int(i)) => i,
            other => panic!("{other:?}"),
        }
    }

    /// The string's cell is replaced by one int, the string's first UTF-16 unit: `MOVZX EAX, word ptr [EAX]` at
    /// 0x0066931A loads the one word at the buffer's start, so "AB" answers 'A'.
    #[test]
    fn char_to_int_answers_the_first_unit() {
        assert_eq!(char_to_int_stack("A"), [Value::Int(9), Value::Int(65)]);
        assert_eq!(char_to_int("AB"), 65);
        assert_eq!(char_to_int("a"), 97);
        assert_eq!(char_to_int("0"), 48);
    }

    /// The unit is zero-extended (`MOVZX EAX, word ptr` at 0x0066931A): a unit at or above 0x8000 stays positive, and a
    /// character beyond the BMP answers its high surrogate.
    #[test]
    fn char_to_int_zero_extends_the_unit() {
        assert_eq!(char_to_int("\u{FFFF}"), 65535);
        assert_eq!(char_to_int("\u{8000}x"), 0x8000);
        assert_eq!(char_to_int("\u{E9}"), 0xE9);
        assert_eq!(char_to_int("\u{1F600}"), 0xD83D);
    }

    /// The empty string answers 0: the unit read is the buffer's terminator.
    #[test]
    fn char_to_int_of_the_empty_string_is_zero() {
        assert_eq!(char_to_int_stack(""), [Value::Int(9), Value::Int(0)]);
    }

    /// A top cell that is not a string fails StackPopString 0x00A2F4C0, and the command with it (-639 at 0x00669304):
    /// no int is pushed in its place.
    #[test]
    fn char_to_int_fails_without_a_string() {
        for top in [Value::Int(65), Value::Float(65.0), Value::Resource("A".into())] {
            let mut world = World::default();
            let act = Op::Action {
                command: CHAR_TO_INT,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(top), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(machine.stack().len() <= 1, "{:?}", machine.stack());
        }
    }

    /// FeetToMeters 0x0064FD70 of one cell, under a marker int: the whole stack after it.
    fn feet_to_meters_stack(cell: Value) -> Vec<Value> {
        let act = Op::Action {
            command: FEET_TO_METERS,
            args: 1,
        };
        run(vec![Op::Const(Value::Int(9)), Op::Const(cell), act, Op::Retn])
    }

    fn feet_to_meters(x: f32) -> f32 {
        match feet_to_meters_stack(Value::Float(x)).pop() {
            Some(Value::Float(m)) => m,
            other => panic!("{other:?}"),
        }
    }

    /// The float's cell is replaced by one float, the feet in metres; what lay below is untouched.
    #[test]
    fn feet_to_meters_replaces_the_float_with_its_metres() {
        let stack = feet_to_meters_stack(Value::Float(10.0));
        assert_eq!(stack, [Value::Int(9), Value::Float((10.0f64 * 0.3048) as f32)]);
        assert!((feet_to_meters(10.0) - 3.048).abs() < 1e-6);
    }

    /// The factor is the double 0.3048 (0x00B07D98): the float is widened, multiplied in double (`FMUL double ptr` at
    /// 0x0064FD95) and rounded once (`FSTP float` at 0x0064FDA1), which is not always the float product with 0.3048f32.
    #[test]
    fn feet_to_meters_multiplies_by_the_double_and_rounds_once() {
        let mut differs = false;
        for i in 1..=1000 {
            let x = i as f32 * 1.37;
            let m = feet_to_meters(x);
            assert_eq!(m.to_bits(), ((f64::from(x) * 0.3048) as f32).to_bits(), "{x}");
            differs |= m != x * 0.3048f32;
        }
        assert!(differs, "some product rounds apart from the float one");
    }

    /// A plain multiply: zero and its sign kept, a negative stays negative, infinity infinite, NaN NaN.
    #[test]
    fn feet_to_meters_is_a_plain_multiply() {
        assert_eq!(feet_to_meters(0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(feet_to_meters(-0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(feet_to_meters(-10.0), (-10.0f64 * 0.3048) as f32);
        assert_eq!(feet_to_meters(f32::INFINITY), f32::INFINITY);
        assert_eq!(feet_to_meters(f32::NEG_INFINITY), f32::NEG_INFINITY);
        assert!(feet_to_meters(f32::NAN).is_nan());
    }

    /// A top cell that is not a float fails StackPopFloat 0x00A2F410, and the command with it (-639 at 0x0064FD86):
    /// nothing is pushed.
    #[test]
    fn feet_to_meters_fails_without_a_float_and_pushes_nothing() {
        for top in [Value::Int(10), Value::Object(10)] {
            let mut world = World::default();
            let act = Op::Action {
                command: FEET_TO_METERS,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(top), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::Float(_))), "{stack:?}");
        }
    }

    /// The conversions keep the exe's results (IntToChar 0x0064FCA0 writes the number, FloatToInt 0x0064F3F0 gives the x87
    /// indefinite out of range, ObjectToString 0x0064F890 the signed id, ToString 0x00668F30 a string's refusal).
    #[test]
    fn conversions_answer_as_the_exe_does_not_as_script_ldf_says() {
        let one = |ops: Vec<Op>| run(ops).pop().unwrap();
        let act = |c: u16| Op::Action { command: c, args: 1 };
        assert_eq!(one(vec![Op::Const(Value::Int(65)), act(60), Op::Retn]), text("65"));
        assert_eq!(one(vec![Op::Const(Value::Int(200)), act(60), Op::Retn]), text("-56"));
        assert_eq!(
            one(vec![Op::Const(Value::Float(f32::NAN)), act(49), Op::Retn]),
            Value::Int(i32::MIN)
        );
        assert_eq!(
            one(vec![Op::Const(Value::Float(-2.9)), act(49), Op::Retn]),
            Value::Int(-2)
        );
        assert_eq!(
            one(vec![Op::Const(Value::Object(OBJECT_INVALID)), act(54), Op::Retn]),
            text("-1")
        );
        assert_eq!(
            one(vec![s("x"), act(149), Op::Retn]),
            text("(can not cast variable to string)")
        );
        assert_eq!(
            one(vec![Op::Const(Value::Float(1.5)), act(149), Op::Retn]),
            text("1.500000")
        );
        assert_eq!(
            one(vec![Op::Const(Value::Float(3.0)), act(62), Op::Retn]),
            Value::Float(3.0 * 0.9114)
        );
    }

    /// COMMAND_SPLITSTRING 0x00672EA0 answers an empty string[] for any string (its pieces go into a vector the
    /// pushed array is not built from): a script that splits gets nothing, as in vanilla.
    #[test]
    fn splitting_a_string_gives_the_empty_array_vanilla_gives() {
        let stack = run(vec![
            s("a,b,,c"),
            Op::Action {
                command: EC_SPLIT_STRING,
                args: 1,
            },
            s(""),
            Op::Action {
                command: EC_SPLIT_STRING,
                args: 1,
            },
            Op::Retn,
        ]);
        assert_eq!(
            stack,
            [Value::array(STRINGS, Vec::new()), Value::array(STRINGS, Vec::new())]
        );
    }

    /// SplitString 0x00672EA0 of one string cell, under a marker int: the whole stack after it.
    fn split_string_stack(t: &str) -> Vec<Value> {
        let act = Op::Action {
            command: EC_SPLIT_STRING,
            args: 1,
        };
        run(vec![Op::Const(Value::Int(9)), s(t), act, Op::Retn])
    }

    /// The string's cell is replaced by one string array (ScriptArray::ScriptArray 0x00A2E5B0 stores 0x42 at
    /// 0x00A2E5D9); what lay below is untouched.
    #[test]
    fn split_string_replaces_the_string_with_one_string_array() {
        let stack = split_string_stack("x");
        assert_eq!(stack.len(), 2, "{stack:?}");
        assert_eq!(stack[0], Value::Int(9));
        assert!(matches!(stack[1], Value::Array(STRINGS, _)), "{stack:?}");
    }

    /// The array is empty whatever the string: one piece, several, empty pieces, only commas, other delimiters.
    #[test]
    fn split_string_answers_an_empty_array_whatever_the_string() {
        for t in ["abc", "a,b", ",,,", "a b;c", " , "] {
            assert_eq!(
                split_string_stack(t),
                [Value::Int(9), Value::array(STRINGS, Vec::new())],
                "{t:?}"
            );
        }
    }

    /// A top cell that is not a string fails StackPopString 0x00A2F4C0, a resource's too, and the command with it
    /// (-639 at 0x00672F22): no array is pushed.
    #[test]
    fn split_string_fails_without_a_string_and_pushes_no_array() {
        for top in [Value::Int(1), Value::Float(1.0), Value::Resource("a,b".into())] {
            let mut world = World::default();
            let act = Op::Action {
                command: EC_SPLIT_STRING,
                args: 1,
            };
            let script = Arc::new(Script::assemble("test", vec![Op::Const(top), act, Op::Retn]));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::Array(..))), "{stack:?}");
        }
    }

    #[test]
    fn positions_and_counts_are_unsigned_units_and_never_fail() {
        // strings.md: a negative count is a huge one, so Left/Right/SubString give what is there and InsertString past
        // the end (or at a negative position) leaves its destination (0x004C25D0).
        assert_eq!(string_left("abc", -1), "abc");
        assert_eq!(string_right("abc", -1), "abc");
        assert_eq!(string_left("abc", 2), "ab");
        assert_eq!(string_right("abc", 2), "bc");
        assert_eq!(sub_string("abcd", 1, -1), "bcd");
        assert_eq!(insert_string("ad", "bc", 1), "abcd");
        assert_eq!(insert_string("ad", "bc", 2), "adbc");
        assert_eq!(insert_string("ad", "bc", 3), "ad");
        assert_eq!(insert_string("ad", "bc", -1), "ad");
        // A character outside the Basic Multilingual Plane is two units.
        assert_eq!(string_left("\u{1F600}a", 2), "\u{1F600}");
    }

    /// StringLeft 0x00650170 run as a script runs it, the count pushed first and the string on top, under a marker int:
    /// the whole stack after it.
    fn string_left_stack(t: &str, n: i32) -> Vec<Value> {
        run(vec![
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(n)),
            s(t),
            Op::Action {
                command: STRING_LEFT,
                args: 2,
            },
            Op::Retn,
        ])
    }

    /// The string is popped first (0x006501C8), then the count (0x00650205), and one string is pushed (0x00650249): the
    /// marker below is left as it was.
    #[test]
    fn string_left_0x00650170_pops_the_string_then_the_count_and_pushes_one_string() {
        assert_eq!(string_left_stack("abc", 2), [Value::Int(9), text("ab")]);
    }

    /// Fewer units than the length: the first `count` UTF-16 units, a character outside the Basic Multilingual Plane
    /// being two (ECString::Left 0x004C30F0, called at 0x0065021C).
    #[test]
    fn string_left_0x00650170_gives_the_first_count_units() {
        assert_eq!(string_left_stack("abcd", 1), [Value::Int(9), text("a")]);
        assert_eq!(string_left_stack("abcd", 3), [Value::Int(9), text("abc")]);
        assert_eq!(string_left_stack("\u{1F600}ab", 3), [Value::Int(9), text("\u{1F600}a")]);
    }

    /// A count of 0 gives the empty string; a count at or past the length gives the whole string, without failing.
    #[test]
    fn string_left_0x00650170_clamps_the_count_to_the_length() {
        assert_eq!(string_left_stack("abc", 0), [Value::Int(9), text("")]);
        assert_eq!(string_left_stack("abc", 3), [Value::Int(9), text("abc")]);
        assert_eq!(string_left_stack("abc", 100), [Value::Int(9), text("abc")]);
        assert_eq!(string_left_stack("", 2), [Value::Int(9), text("")]);
    }

    /// The count is unsigned: a negative one is huge, so the whole string is given.
    #[test]
    fn string_left_0x00650170_of_a_negative_count_is_the_whole_string() {
        assert_eq!(string_left_stack("abc", -1), [Value::Int(9), text("abc")]);
        assert_eq!(string_left_stack("abc", i32::MIN), [Value::Int(9), text("abc")]);
    }

    /// StringLeft over the given cells: whether the run failed, and the stack it left.
    fn string_left_failing(cells: Vec<Op>) -> Vec<Value> {
        let mut ops = cells;
        ops.push(Op::Action {
            command: STRING_LEFT,
            args: 2,
        });
        ops.push(Op::Retn);
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        machine.stack().to_vec()
    }

    /// A top cell that is not a string fails StackPopString (0x006501C8): the command fails (-0x27F at 0x006501F0) and
    /// pushes no string.
    #[test]
    fn string_left_0x00650170_without_a_string_on_top_fails_and_pushes_nothing() {
        for cells in [
            vec![s("abc"), Op::Const(Value::Int(2))],
            vec![Op::Const(Value::Int(2)), Op::Const(Value::Float(1.0))],
            vec![],
        ] {
            let stack = string_left_failing(cells);
            assert!(!stack.contains(&text("ab")), "{stack:?}");
            assert!(!stack.contains(&text("")), "{stack:?}");
        }
    }

    /// A string on top with no int under it fails StackPopInteger (0x00650205, JZ at 0x0065020C): nothing is pushed.
    #[test]
    fn string_left_0x00650170_without_a_count_fails_and_pushes_nothing() {
        for cells in [vec![Op::Const(Value::Float(2.0)), s("abc")], vec![s("abc")]] {
            let stack = string_left_failing(cells);
            assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    /// InsertString puts the whole of the string inside its destination before the unit at the position, keeping what
    /// follows (0x004C25E3 inserts from 0 for a count of -1: all of it).
    #[test]
    fn insert_string_inside_puts_all_of_it_before_the_position() {
        assert_eq!(insert_string("ae", "bcd", 1), "abcde");
        assert_eq!(insert_string("ae", "bcd", 0), "bcdae");
    }

    /// At a position equal to the destination's length the string goes on the end: the test is JA (0x004C25D7).
    #[test]
    fn insert_string_at_the_length_appends() {
        assert_eq!(insert_string("ab", "cd", 2), "abcd");
        assert_eq!(insert_string("", "cd", 0), "cd");
    }

    /// Past the end the destination comes back as it is, with no failure (0x004C25D7 jumps to the return).
    #[test]
    fn insert_string_past_the_end_leaves_the_destination() {
        assert_eq!(insert_string("ab", "cd", 3), "ab");
        assert_eq!(insert_string("", "cd", 1), "");
        assert_eq!(insert_string("ab", "cd", i32::MAX), "ab");
    }

    /// A negative position is compared unsigned (JA at 0x004C25D7), so it is a huge one: the destination stays.
    #[test]
    fn insert_string_at_a_negative_position_leaves_the_destination() {
        assert_eq!(insert_string("ab", "cd", -1), "ab");
        assert_eq!(insert_string("ab", "cd", i32::MIN), "ab");
        assert_eq!(insert_string("", "cd", -1), "");
    }

    /// Positions are UTF-16 units: a character outside the Basic Multilingual Plane takes two of them.
    #[test]
    fn insert_string_positions_count_utf16_units() {
        assert_eq!(insert_string("\u{1F600}a", "b", 2), "\u{1F600}ba");
        assert_eq!(insert_string("\u{1F600}a", "b", 3), "\u{1F600}ab");
        assert_eq!(insert_string("\u{1F600}a", "b", 4), "\u{1F600}a");
    }

    /// An empty string inserts nothing at any position (0x004C139F: a count of 0 skips the splice).
    #[test]
    fn insert_string_of_nothing_leaves_the_destination() {
        assert_eq!(insert_string("ab", "", 0), "ab");
        assert_eq!(insert_string("ab", "", 1), "ab");
        assert_eq!(insert_string("ab", "", 2), "ab");
    }

    /// COMMAND_INSERTSTRING (0x006502B0) takes the destination, then the string, then the position, as a script pushes
    /// them last to first.
    #[test]
    fn insert_string_command_takes_destination_string_and_position_in_order() {
        let stack = run(vec![
            Op::Const(Value::Int(1)),
            s("bc"),
            s("ad"),
            Op::Action {
                command: INSERT_STRING,
                args: 3,
            },
            Op::Retn,
        ]);
        assert_eq!(stack, [text("abcd")]);
    }

    /// InsertString 0x006502B0 run as a script runs it, the position pushed first, then the string, the destination on
    /// top, under a marker int: the whole stack after it.
    fn insert_string_stack(dest: &str, t: &str, at: i32) -> Vec<Value> {
        run(vec![
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(at)),
            s(t),
            s(dest),
            Op::Action {
                command: INSERT_STRING,
                args: 3,
            },
            Op::Retn,
        ])
    }

    /// One string is pushed, the destination after the insert (0x0065037E); the inserted string and the position are
    /// consumed, and the marker below is left as it was.
    #[test]
    fn insert_string_0x006502b0_pushes_only_the_destination() {
        assert_eq!(insert_string_stack("ae", "bcd", 1), [Value::Int(9), text("abcde")]);
        assert_eq!(insert_string_stack("ab", "cd", 2), [Value::Int(9), text("abcd")]);
    }

    /// Past the end, or at a negative position (unsigned, JA at 0x004C25D7), the command still succeeds and pushes the
    /// destination unchanged.
    #[test]
    fn insert_string_0x006502b0_past_the_end_succeeds_with_the_destination() {
        assert_eq!(insert_string_stack("ab", "cd", 3), [Value::Int(9), text("ab")]);
        assert_eq!(insert_string_stack("ab", "cd", -1), [Value::Int(9), text("ab")]);
    }

    /// InsertString over the given cells, expected to fail: the stack it left.
    fn insert_string_failing(cells: Vec<Op>) -> Vec<Value> {
        let mut ops = cells;
        ops.push(Op::Action {
            command: INSERT_STRING,
            args: 3,
        });
        ops.push(Op::Retn);
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        machine.stack().to_vec()
    }

    /// A failed pop of the destination (0x0065030E), the string (0x0065034A) or the position (0x0065035E) fails the
    /// command, which pushes no string.
    #[test]
    fn insert_string_0x006502b0_fails_on_a_failed_pop_and_pushes_nothing() {
        for cells in [
            // No destination string on top.
            vec![Op::Const(Value::Int(1)), s("bc"), Op::Const(Value::Int(5))],
            // No string under the destination.
            vec![Op::Const(Value::Int(1)), Op::Const(Value::Int(5)), s("ad")],
            // No position under the two strings.
            vec![Op::Const(Value::Float(1.0)), s("bc"), s("ad")],
            vec![s("bc"), s("ad")],
        ] {
            let strings_in = cells
                .iter()
                .filter(|op| matches!(op, Op::Const(Value::String(_))))
                .count();
            let stack = insert_string_failing(cells);
            assert!(!stack.contains(&text("abcd")), "{stack:?}");
            let strings_out = stack.iter().filter(|v| matches!(v, Value::String(_))).count();
            assert!(strings_out <= strings_in, "{stack:?}");
        }
    }

    /// FindSubString run as a script runs it: the unit index `wstring::find` (0x004C0FB0, its search 0x004C03F0) answers.
    fn find(s_: &str, sub: &str, start: i32) -> i32 {
        match run(vec![
            Op::Const(Value::Int(start)),
            s(sub),
            s(s_),
            Op::Action {
                command: FIND_SUB_STRING,
                args: 3,
            },
            Op::Retn,
        ])[..]
        {
            [Value::Int(i)] => i,
            ref other => panic!("{other:?}"),
        }
    }

    /// A start past the length finds nothing, whatever is sought; negative is unsigned, so past the end too
    /// (0x004C0FC3).
    #[test]
    fn find_past_the_end_is_minus_one() {
        assert_eq!(find("abc", "a", 4), -1);
        assert_eq!(find("abc", "", 4), -1);
        assert_eq!(find("abc", "a", -1), -1);
        assert_eq!(find("abc", "", -1), -1);
    }

    /// An empty string sought is found at the start, the length itself included (0x004C03FE).
    #[test]
    fn find_of_the_empty_string_is_the_start() {
        assert_eq!(find("abc", "", 0), 0);
        assert_eq!(find("abc", "", 2), 2);
        assert_eq!(find("abc", "", 3), 3);
        assert_eq!(find("", "", 0), 0);
    }

    /// The first occurrence beginning at or after the start, counted from the string's beginning in UTF-16 units.
    #[test]
    fn find_gives_the_first_occurrence_at_or_after_the_start() {
        assert_eq!(find("abcabc", "bc", 0), 1);
        assert_eq!(find("abcabc", "bc", 1), 1);
        assert_eq!(find("abcabc", "bc", 2), 4);
        assert_eq!(find("aaa", "aa", 0), 0);
        assert_eq!(find("aaa", "aa", 1), 1);
        // A character outside the Basic Multilingual Plane is two units.
        assert_eq!(find("\u{1F600}ab", "b", 0), 3);
    }

    /// Units are compared exactly: no folding of case.
    #[test]
    fn find_is_case_sensitive() {
        assert_eq!(find("Left", "left", 0), -1);
        assert_eq!(find("LEFT", "Left", 0), -1);
        assert_eq!(find("xLeft", "Left", 0), 1);
    }

    /// Nothing at or after the start gives -1: an occurrence only before it, a sought string longer than what is
    /// left (0x004C0411), a start at the length (0x004C0406), no occurrence at all.
    #[test]
    fn find_without_an_occurrence_is_minus_one() {
        assert_eq!(find("abcx", "bc", 2), -1);
        assert_eq!(find("abc", "abcd", 0), -1);
        assert_eq!(find("abc", "bc", 2), -1);
        assert_eq!(find("abc", "c", 3), -1);
        assert_eq!(find("abc", "x", 0), -1);
        assert_eq!(find("", "a", 0), -1);
    }

    /// An occurrence at the beginning is 0, so `find(..) == 0` (RaiseAbilityImpact 0x006AF430 with "Left") is
    /// "begins with": "|Left" finds it at 1, not 0.
    #[test]
    fn find_is_zero_only_for_a_string_beginning_with_the_one_sought() {
        assert_eq!(find("Left", "Left", 0), 0);
        assert_eq!(find("LeftHand|PlayHit", "Left", 0), 0);
        assert_eq!(find("|Left", "Left", 0), 1);
        assert_eq!(find("|PlayHit", "Left", 0), -1);
    }

    /// A location cell in `world` at `area` and `position`, as StackPopEngineStructure of type 1 pops it.
    fn location_cell(world: &mut World, area: u32, position: crate::math::Vec3) -> Value {
        let l = crate::game::commands::Location {
            area,
            position,
            ..Default::default()
        };
        Value::Engine(crate::scripting::value::Engine {
            kind: crate::game::commands::LOCATION,
            id: world.keep(crate::world::state::engine_structures::EngineData::Location(l)),
        })
    }

    /// GetDistanceBetweenLocations 0x00655B70 of two locations (the first popped on top) under a marker int: the
    /// whole stack after it.
    fn distance_stack(a: (u32, Vec3), b: (u32, Vec3)) -> Vec<Value> {
        let mut world = World::default();
        let (first, second) = (location_cell(&mut world, a.0, a.1), location_cell(&mut world, b.0, b.1));
        let ops = vec![
            Op::Const(Value::Int(9)),
            Op::Const(second),
            Op::Const(first),
            Op::Action {
                command: GET_DISTANCE_BETWEEN_LOCATIONS,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        machine.stack().to_vec()
    }

    fn distance(a: (u32, Vec3), b: (u32, Vec3)) -> f32 {
        match distance_stack(a, b)[..] {
            [Value::Int(9), Value::Float(f)] => f,
            ref other => panic!("{other:?}"),
        }
    }

    /// The same area id at +0x20 of both (0x00655BC7): the 3D distance between the positions.
    #[test]
    fn get_distance_between_locations_0x00655b70_in_one_area_is_the_3d_distance() {
        assert_eq!(
            distance((5, Vec3::new(1.0, 2.0, 3.0)), (5, Vec3::new(4.0, 6.0, 15.0))),
            13.0
        );
        assert_eq!(
            distance((5, Vec3::new(1.0, 2.0, 3.0)), (5, Vec3::new(1.0, 2.0, 3.0))),
            0.0
        );
        assert_eq!(
            distance((0, Vec3::new(0.0, 0.0, 0.0)), (0, Vec3::new(0.0, 0.0, -2.0))),
            2.0
        );
    }

    /// Different areas answer -1.0 (the float at 0x00AE2E00), even for the same position.
    #[test]
    fn get_distance_between_locations_0x00655b70_across_areas_is_minus_one() {
        assert_eq!(
            distance((5, Vec3::new(1.0, 2.0, 3.0)), (6, Vec3::new(1.0, 2.0, 3.0))),
            -1.0
        );
        assert_eq!(
            distance((5, Vec3::new(1.0, 2.0, 3.0)), (6, Vec3::new(4.0, 6.0, 15.0))),
            -1.0
        );
    }

    /// The difference is a float (`SUBPS` 0x00655BFE), the squares are summed unrounded and stored once as a float
    /// (0x00655C22), and the square root is rounded to a float (0x00655C2F).
    #[test]
    fn get_distance_between_locations_0x00655b70_rounds_the_sum_once_then_the_root() {
        for (a, b) in [
            (Vec3::new(0.1, 0.2, 0.3), Vec3::new(1.7, -2.9, 3.3)),
            (Vec3::new(1234.567, -89.01, 2.5), Vec3::new(-0.333, 4567.89, 10.125)),
            (Vec3::new(16_777_215.0, 3.0, 0.0), Vec3::new(0.0, 0.0, 7.0)),
        ] {
            let d = [b.x - a.x, b.y - a.y, b.z - a.z].map(f64::from);
            let sum = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f32;
            assert_eq!(distance((1, a), (1, b)), f64::from(sum).sqrt() as f32, "{a:?} {b:?}");
        }
    }

    /// Two locations are popped and one float pushed; which is popped first does not change it.
    #[test]
    fn get_distance_between_locations_0x00655b70_pushes_one_float_either_way_round() {
        let (a, b) = ((3, Vec3::new(0.5, -1.25, 8.0)), (3, Vec3::new(-7.0, 2.0, 0.125)));
        assert_eq!(distance_stack(a, b).len(), 2);
        assert_eq!(distance(a, b), distance(b, a));
    }

    /// A cell that is not a location, first or second, fails StackPopEngineStructure (0x00655B8E, 0x00655BB0): the
    /// command fails and pushes no float.
    #[test]
    fn get_distance_between_locations_0x00655b70_without_two_locations_fails_and_pushes_nothing() {
        for which in 0..3 {
            let mut world = World::default();
            let l = location_cell(&mut world, 1, Vec3::new(1.0, 2.0, 3.0));
            let cells = match which {
                0 => vec![Op::Const(l), Op::Const(Value::Int(4))],
                1 => vec![Op::Const(Value::Int(4)), Op::Const(l)],
                _ => vec![Op::Const(l)],
            };
            let mut ops = cells;
            ops.push(Op::Action {
                command: GET_DISTANCE_BETWEEN_LOCATIONS,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(
                !machine.stack().iter().any(|v| matches!(v, Value::Float(_))),
                "{:?}",
                machine.stack()
            );
        }
    }

    /// ResourceToString 0x00655E90 of the given top cell under a marker int: the whole stack after it.
    fn resource_to_string_stack(top: Value) -> Vec<Value> {
        run(vec![
            Op::Const(Value::Int(9)),
            Op::Const(top),
            Op::Action {
                command: RESOURCE_TO_STRING,
                args: 1,
            },
            Op::Retn,
        ])
    }

    /// The resource's text comes back as it is (operator= 0x00655F1E): no case change, the extension kept or absent
    /// as it was, the empty resource the empty string.
    #[test]
    fn resource_to_string_0x00655e90_gives_the_text_unchanged() {
        for r in ["gen_im_wep_swd", "Gen_IM_Wep.UTI", "abc.ncs", ""] {
            assert_eq!(
                resource_to_string_stack(Value::Resource(r.into())),
                [Value::Int(9), text(r)],
                "{r}"
            );
        }
    }

    /// One string is pushed in the resource's place (0x00655F2E); the cell below stays.
    #[test]
    fn resource_to_string_0x00655e90_pushes_one_string_in_the_resources_place() {
        let stack = resource_to_string_stack(Value::Resource("x".into()));
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], Value::Int(9));
        assert!(matches!(stack[1], Value::String(_)));
    }

    /// A top cell not a resource, a string among them, fails StackPopResource (0x00655EEE): the command fails and pushes
    /// no string.
    #[test]
    fn resource_to_string_0x00655e90_without_a_resource_fails_and_pushes_nothing() {
        for cells in [vec![s("abc")], vec![Op::Const(Value::Int(1))], vec![]] {
            let strings_in = cells
                .iter()
                .filter(|op| matches!(op, Op::Const(Value::String(_))))
                .count();
            let mut ops = cells;
            ops.push(Op::Action {
                command: RESOURCE_TO_STRING,
                args: 1,
            });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let strings_out = machine.stack().iter().filter(|v| matches!(v, Value::String(_))).count();
            assert!(strings_out <= strings_in, "{:?}", machine.stack());
        }
    }

    /// FindSubString 0x00650550 under a marker int: the whole stack after it.
    fn find_stack(s_: &str, sub: &str, start: i32) -> Vec<Value> {
        run(vec![
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(start)),
            s(sub),
            s(s_),
            Op::Action {
                command: FIND_SUB_STRING,
                args: 3,
            },
            Op::Retn,
        ])
    }

    /// The string searched is popped first (0x006505A7), the one sought second (0x006505DF), the start third
    /// (0x006505F9): swapped, "abc" would be sought in "ab" and not found.
    #[test]
    fn find_sub_string_0x00650550_pops_the_string_then_the_sought_then_the_start() {
        assert_eq!(find_stack("abc", "ab", 0), [Value::Int(9), Value::Int(0)]);
        assert_eq!(find_stack("xab", "ab", 1), [Value::Int(9), Value::Int(1)]);
    }

    /// One int is pushed (0x0065061C), found or not; the strings and the start are consumed and the marker stays.
    #[test]
    fn find_sub_string_0x00650550_pushes_only_the_index() {
        assert_eq!(find_stack("abc", "c", 0), [Value::Int(9), Value::Int(2)]);
        assert_eq!(find_stack("abc", "x", 0), [Value::Int(9), Value::Int(-1)]);
        assert_eq!(find_stack("abc", "a", -1), [Value::Int(9), Value::Int(-1)]);
    }

    /// A failed pop of the string (0x006505B2), the one sought (0x006505E6) or the start (0x00650604) fails the command,
    /// which pushes no int.
    #[test]
    fn find_sub_string_0x00650550_fails_on_a_failed_pop_and_pushes_nothing() {
        for cells in [
            vec![Op::Const(Value::Int(0)), s("b"), Op::Const(Value::Float(1.0))],
            vec![Op::Const(Value::Int(0)), Op::Const(Value::Float(1.0)), s("abc")],
            vec![Op::Const(Value::Float(0.0)), s("b"), s("abc")],
            vec![s("b"), s("abc")],
        ] {
            let ints_in = cells.iter().filter(|op| matches!(op, Op::Const(Value::Int(_)))).count();
            let mut ops = cells;
            ops.push(Op::Action {
                command: FIND_SUB_STRING,
                args: 3,
            });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let ints_out = machine.stack().iter().filter(|v| matches!(v, Value::Int(_))).count();
            assert!(ints_out <= ints_in, "{:?}", machine.stack());
            assert!(!machine.stack().contains(&Value::Int(1)), "{:?}", machine.stack());
        }
    }

    /// SubString 0x006503F0 run as a script runs it, the count pushed first, then the start, the string on top, under a
    /// marker int: the whole stack after it.
    fn sub_string_stack(t: &str, start: i32, count: i32) -> Vec<Value> {
        run(vec![
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(count)),
            Op::Const(Value::Int(start)),
            s(t),
            Op::Action {
                command: SUB_STRING,
                args: 3,
            },
            Op::Retn,
        ])
    }

    /// The string is popped first (0x00650447), the start second (0x00650483), the count third (0x00650497): with the
    /// two ints swapped "abcdef" from 1 for 3 would be "def", not "bcd".
    #[test]
    fn sub_string_0x006503f0_pops_the_string_then_the_start_then_the_count() {
        assert_eq!(sub_string_stack("abcdef", 1, 3), [Value::Int(9), text("bcd")]);
        assert_eq!(sub_string_stack("abcdef", 3, 1), [Value::Int(9), text("d")]);
    }

    /// One string is pushed in the three arguments' place (0x006504E0), `substr(start, count)` (0x006504B3): the units
    /// from `start`, `count` of them, counted in UTF-16 units; the cell below stays.
    #[test]
    fn sub_string_0x006503f0_pushes_one_string_of_count_units_from_start() {
        assert_eq!(sub_string_stack("abcd", 0, 4), [Value::Int(9), text("abcd")]);
        assert_eq!(sub_string_stack("abcd", 2, 1), [Value::Int(9), text("c")]);
        // A character outside the Basic Multilingual Plane is two units: "b" is unit 3.
        assert_eq!(sub_string_stack("a\u{1F600}bc", 3, 1), [Value::Int(9), text("b")]);
        assert_eq!(
            sub_string_stack("a\u{1F600}bc", 1, 2),
            [Value::Int(9), text("\u{1F600}")]
        );
    }

    /// The count goes to `substr` as it is, an unsigned size (0x006504A0): a negative one, or one past what is left,
    /// gives the rest of the string from the start.
    #[test]
    fn sub_string_0x006503f0_a_negative_or_too_long_count_gives_the_rest() {
        assert_eq!(sub_string_stack("abcd", 1, -1), [Value::Int(9), text("bcd")]);
        assert_eq!(sub_string_stack("abcd", 1, i32::MIN), [Value::Int(9), text("bcd")]);
        assert_eq!(sub_string_stack("abcd", 2, 100), [Value::Int(9), text("cd")]);
        assert_eq!(sub_string_stack("abcd", 0, i32::MAX), [Value::Int(9), text("abcd")]);
    }

    /// A start that is the string's length is not past the end: the empty string, pushed without failure. So is a count
    /// of 0 anywhere inside.
    #[test]
    fn sub_string_0x006503f0_a_start_at_the_end_or_a_count_of_0_gives_the_empty_string() {
        assert_eq!(sub_string_stack("abcd", 4, 2), [Value::Int(9), text("")]);
        assert_eq!(sub_string_stack("abcd", 4, -1), [Value::Int(9), text("")]);
        assert_eq!(sub_string_stack("", 0, 1), [Value::Int(9), text("")]);
        assert_eq!(sub_string_stack("abcd", 1, 0), [Value::Int(9), text("")]);
    }

    /// A failed pop of the string (0x0065044E), the start (0x0065048A) or the count (0x0065049E) fails the command, which
    /// pushes no string.
    #[test]
    fn sub_string_0x006503f0_fails_on_a_failed_pop_and_pushes_nothing() {
        for cells in [
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(1.0)),
            ],
            vec![Op::Const(Value::Int(1)), Op::Const(Value::Float(0.0)), s("abc")],
            vec![Op::Const(Value::Float(1.0)), Op::Const(Value::Int(0)), s("abc")],
            vec![Op::Const(Value::Int(0)), s("abc")],
        ] {
            let mut ops = cells;
            ops.push(Op::Action {
                command: SUB_STRING,
                args: 3,
            });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            // The result of any of these would be a string the arguments do not hold: "a", "ab" or "abc" is never left
            // as a new cell, and no string is on top.
            assert!(
                !matches!(machine.stack().last(), Some(Value::String(_))),
                "{:?}",
                machine.stack()
            );
        }
    }

    /// StringUpperCase run as a script runs it (COMMAND_STRINGUPPERCASE 0x0064FE30, its rule 0x004C38E0).
    fn upper(s_: &str) -> Value {
        match &run(vec![
            s(s_),
            Op::Action {
                command: STRING_UPPER_CASE,
                args: 1,
            },
            Op::Retn,
        ])[..]
        {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Each of 'a'..'z' (0x61..0x7A, the test at 0x004C3933) loses 0x20: its upper-case letter.
    #[test]
    fn upper_case_raises_each_ascii_lower_case_letter() {
        assert_eq!(upper("abcdefghijklmnopqrstuvwxyz"), text("ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
        assert_eq!(upper("aBc"), text("ABC"));
    }

    /// Every unit outside 'a'..'z' is copied as it is, the neighbours of the range ('`' and '{') too.
    #[test]
    fn upper_case_copies_every_other_ascii_unit() {
        assert_eq!(upper("`{AZ09 _-!@~"), text("`{AZ09 _-!@~"));
    }

    /// No locale: a letter outside ASCII keeps its case, and a character outside the Basic Multilingual Plane is copied.
    #[test]
    fn upper_case_leaves_non_ascii_letters() {
        assert_eq!(upper("\u{e9}\u{3b1}\u{1F600}a"), text("\u{e9}\u{3b1}\u{1F600}A"));
    }

    /// The result is the source's length: the empty string gives the empty string.
    #[test]
    fn upper_case_keeps_the_length() {
        assert_eq!(upper(""), text(""));
        let Value::String(r) = upper("a\u{1F600}b") else {
            panic!()
        };
        assert_eq!(r.encode_utf16().count(), 4);
    }

    /// StackPopString (0x0064FE87) takes the one string and StackPushString (0x0064FECA) puts back one: the cells below
    /// are left as they were.
    #[test]
    fn upper_case_pops_one_string_and_pushes_one() {
        let stack = run(vec![
            Op::Const(Value::Int(9)),
            s("below"),
            s("ab"),
            Op::Action {
                command: STRING_UPPER_CASE,
                args: 1,
            },
            Op::Retn,
        ]);
        assert_eq!(stack, [Value::Int(9), text("below"), text("AB")]);
    }

    /// A top cell that is not a string, or an empty stack, fails StackPopString (0x0064FE87): the command fails
    /// (-0x27F at 0x0064FEAE) and pushes no string.
    #[test]
    fn upper_case_of_a_cell_that_is_not_a_string_fails_and_pushes_nothing() {
        for pushed in [
            vec![Op::Const(Value::Int(7))],
            vec![Op::Const(Value::Float(1.0))],
            vec![],
        ] {
            let mut ops = pushed;
            ops.push(Op::Action {
                command: STRING_UPPER_CASE,
                args: 1,
            });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    /// StringLowerCase run as a script runs it (COMMAND_STRINGLOWERCASE 0x0064FF30, its rule 0x004C3A50).
    fn lower(s_: &str) -> Value {
        match &run(vec![
            s(s_),
            Op::Action {
                command: STRING_LOWER_CASE,
                args: 1,
            },
            Op::Retn,
        ])[..]
        {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Each of 'A'..'Z' (0x41..0x5A, the test at 0x004C3AA3) gains 0x20: its lower-case letter.
    #[test]
    fn lower_case_lowers_each_ascii_upper_case_letter() {
        assert_eq!(lower("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), text("abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(lower("AbC"), text("abc"));
    }

    /// Every unit outside 'A'..'Z' is copied as it is, the neighbours of the range ('@' and '[') too.
    #[test]
    fn lower_case_copies_every_other_ascii_unit() {
        assert_eq!(lower("@[az09 _-!`~"), text("@[az09 _-!`~"));
    }

    /// No locale: a letter outside ASCII keeps its case, and a character outside the Basic Multilingual Plane is copied.
    #[test]
    fn lower_case_leaves_non_ascii_letters() {
        assert_eq!(lower("\u{c9}\u{391}\u{1F600}A"), text("\u{c9}\u{391}\u{1F600}a"));
    }

    /// The result is the source's length: the empty string gives the empty string.
    #[test]
    fn lower_case_keeps_the_length() {
        assert_eq!(lower(""), text(""));
        let Value::String(r) = lower("A\u{1F600}B") else {
            panic!()
        };
        assert_eq!(r.encode_utf16().count(), 4);
    }

    /// StackPopString (0x0064FF87) takes the one string and StackPushString (0x0064FFCA) puts back one: the cells below
    /// are left as they were.
    #[test]
    fn lower_case_pops_one_string_and_pushes_one() {
        let stack = run(vec![
            Op::Const(Value::Int(9)),
            s("BELOW"),
            s("AB"),
            Op::Action {
                command: STRING_LOWER_CASE,
                args: 1,
            },
            Op::Retn,
        ]);
        assert_eq!(stack, [Value::Int(9), text("BELOW"), text("ab")]);
    }

    /// A top cell that is not a string, or an empty stack, fails StackPopString (0x0064FF87): the command fails
    /// (-0x27F at 0x0064FFAE) and pushes no string.
    #[test]
    fn lower_case_of_a_cell_that_is_not_a_string_fails_and_pushes_nothing() {
        for pushed in [
            vec![Op::Const(Value::Int(7))],
            vec![Op::Const(Value::Float(1.0))],
            vec![],
        ] {
            let mut ops = pushed;
            ops.push(Op::Action {
                command: STRING_LOWER_CASE,
                args: 1,
            });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            let stack = machine.stack();
            assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    #[test]
    fn case_changes_only_ascii_letters() {
        // 0x004C38E0: 'a' to 'z' only, whatever the locale.
        let stack = run(vec![
            s("abc\u{e9}z"),
            Op::Action {
                command: STRING_UPPER_CASE,
                args: 1,
            },
            s("ABC\u{c9}Z"),
            Op::Action {
                command: STRING_LOWER_CASE,
                args: 1,
            },
            Op::Retn,
        ]);
        assert_eq!(stack, [text("ABC\u{e9}Z"), text("abc\u{c9}z")]);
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

    #[test]
    fn numbers_are_read_as_the_crt_reads_them() {
        // wcstol with base 0 (0x004C0950): prefixes choose the base, the end is clamped, junk is ignored; HexStringToInt
        // is the same function, so "10" is ten.
        assert_eq!(wcstol("  -42abc"), -42);
        assert_eq!(wcstol("0x1A"), 26);
        assert_eq!(wcstol("010"), 8);
        assert_eq!(wcstol("09"), 0);
        assert_eq!(wcstol("99999999999"), i32::MAX);
        assert_eq!(wcstol("-99999999999"), i32::MIN);
        assert_eq!(wcstol("-2147483648"), i32::MIN);
        assert_eq!(wcstol("none"), 0);
        // wcstoul (0x004C0990): a minus negates modulo 2^32.
        assert_eq!(wcstoul("-1"), u32::MAX);
        assert_eq!(wcstoul("4294967296"), u32::MAX);
        let stack = run(vec![
            s("10"),
            Op::Action {
                command: HEX_STRING_TO_INT,
                args: 1,
            },
            Op::Retn,
        ]);
        assert_eq!(stack, [Value::Int(10)]);
        // wcstod narrowed to a float (0x004C09D0).
        assert_eq!(wcstod_f32(" 1.5e2xyz"), 150.0);
        assert_eq!(wcstod_f32("-.5"), -0.5);
        assert_eq!(wcstod_f32("e5"), 0.0);
        assert_eq!(wcstod_f32("2e"), 2.0);
    }

    /// `ForScript_StringToInt` (0x004C0950) is `wcstol(s, &end, 0)`: C's blanks before the number are skipped.
    #[test]
    fn for_script_string_to_int_skips_leading_blanks() {
        assert_eq!(wcstol(" \t\n\u{b}\u{c}\r7"), 7);
        assert_eq!(wcstol("   12"), 12);
    }

    /// 0x004C0950: one sign is taken, a minus negating the value; a second sign is no digit.
    #[test]
    fn for_script_string_to_int_takes_a_sign() {
        assert_eq!(wcstol("-5"), -5);
        assert_eq!(wcstol("+5"), 5);
        assert_eq!(wcstol(" -0x10"), -16);
        assert_eq!(wcstol("--5"), 0);
    }

    /// 0x004C0950, base 0: `0x` or `0X` reads hex digits, of either case.
    #[test]
    fn for_script_string_to_int_reads_0x_as_hex() {
        assert_eq!(wcstol("0x1A"), 26);
        assert_eq!(wcstol("0Xff"), 255);
        assert_eq!(wcstol("0x10"), 16);
    }

    /// 0x004C0950, base 0: a leading 0 alone is octal, so 8 and 9 end the number.
    #[test]
    fn for_script_string_to_int_reads_a_leading_zero_as_octal() {
        assert_eq!(wcstol("010"), 8);
        assert_eq!(wcstol("0777"), 511);
        assert_eq!(wcstol("09"), 0);
        assert_eq!(wcstol("018"), 1);
    }

    /// 0x004C0950, base 0: anything else is decimal.
    #[test]
    fn for_script_string_to_int_reads_decimal_otherwise() {
        assert_eq!(wcstol("10"), 10);
        assert_eq!(wcstol("123456"), 123456);
    }

    /// 0x004C0950: digits are read as far as the base allows and the rest is ignored (the end pointer is dropped).
    #[test]
    fn for_script_string_to_int_ignores_what_follows_the_digits() {
        assert_eq!(wcstol("42abc"), 42);
        assert_eq!(wcstol("-12z"), -12);
        assert_eq!(wcstol("0x1fg"), 31);
        assert_eq!(wcstol("3.9"), 3);
        assert_eq!(wcstol("7 8"), 7);
    }

    /// 0x004C0950: no readable digits is 0, with nothing reporting the error.
    #[test]
    fn for_script_string_to_int_without_digits_is_zero() {
        assert_eq!(wcstol(""), 0);
        assert_eq!(wcstol("none"), 0);
        assert_eq!(wcstol("-"), 0);
        assert_eq!(wcstol("   "), 0);
        assert_eq!(wcstol("x"), 0);
    }

    /// 0x004C0950: past a 32-bit `long` the value is the type's end on its side; the ends themselves are exact.
    #[test]
    fn for_script_string_to_int_clamps_to_a_32_bit_long() {
        assert_eq!(wcstol("2147483647"), i32::MAX);
        assert_eq!(wcstol("2147483648"), i32::MAX);
        assert_eq!(wcstol("99999999999999999999999"), i32::MAX);
        assert_eq!(wcstol("-2147483648"), i32::MIN);
        assert_eq!(wcstol("-2147483649"), i32::MIN);
        assert_eq!(wcstol("0xFFFFFFFF"), i32::MAX);
    }

    /// `Pow(base, exponent)` run as a script calls it: the exponent pushed first, so the base is popped first.
    fn pow(base: f32, exponent: f32) -> f32 {
        let stack = run(vec![
            Op::Const(Value::Float(exponent)),
            Op::Const(Value::Float(base)),
            Op::Action { command: POW, args: 2 },
            Op::Retn,
        ]);
        match stack.as_slice() {
            [Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// `ScriptCommand::POW` (0x0064EF00): the first float popped (0x0064EF0E) is the base and the second (0x0064EF2D) the
    /// exponent; after the `FXCH` at 0x0064EF5E `_CIpow` raises the first to the second.
    #[test]
    fn pow_0x0064ef00_raises_the_first_popped_to_the_second() {
        assert_eq!(pow(3.0, 2.0), 9.0);
        assert_eq!(pow(2.0, 3.0), 8.0);
        assert_eq!(pow(2.0, -1.0), 0.5);
    }

    /// `ScriptCommand::POW` (0x0064EF00): a base equal to 0 (`FUCOM`, `JP` not taken at 0x0064EF4B) with an exponent below 0
    /// (`FCOM ST2 / TEST AH,1`, 0x0064EF4D) keeps the `FLDZ` zero: +0.0, not infinity, for -0.0 too.
    #[test]
    fn pow_0x0064ef00_zero_base_to_a_negative_exponent_is_zero() {
        assert_eq!(pow(0.0, -1.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(pow(-0.0, -3.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(pow(0.0, -0.5).to_bits(), 0.0f32.to_bits());
    }

    /// `ScriptCommand::POW` (0x0064EF00): `FCOM` sets C0 for an unordered compare (`TEST AH,1` at 0x0064EF51), so a zero base
    /// with a NaN exponent answers 0.0 as for a negative one.
    #[test]
    fn pow_0x0064ef00_zero_base_to_a_nan_exponent_is_zero() {
        assert_eq!(pow(0.0, f32::NAN).to_bits(), 0.0f32.to_bits());
        assert_eq!(pow(-0.0, f32::NAN).to_bits(), 0.0f32.to_bits());
    }

    /// `ScriptCommand::POW` (0x0064EF00): a zero base with an exponent of 0 or more goes to `_CIpow` (`JZ 0x0064ef5c` at
    /// 0x0064EF54): 0^0 is 1, 0^2 is 0.
    #[test]
    fn pow_0x0064ef00_zero_base_to_a_non_negative_exponent_is_the_crts() {
        assert_eq!(pow(0.0, 0.0), 1.0);
        assert_eq!(pow(0.0, 2.0), 0.0);
        assert_eq!(pow(-0.0, 0.0), 1.0);
    }

    /// `ScriptCommand::POW` (0x0064EF00): a NaN base is not zero to the test (unordered sets C3 and C2, `TEST AH,0x44` even,
    /// `JP` at 0x0064EF4B taken), so it goes to `_CIpow` whatever the exponent: NaN^-1 is NaN, never the forced 0.0.
    #[test]
    fn pow_0x0064ef00_nan_base_goes_to_the_crt() {
        assert!(pow(f32::NAN, -1.0).is_nan());
        assert!(pow(f32::NAN, f32::NAN).is_nan());
        assert!(pow(f32::NAN, 2.0).is_nan());
    }

    /// `ScriptCommand::POW` (0x0064EF00): `_CIpow` (0x0064EF60) works in double and the answer is rounded once to a float
    /// (`FSTP float ptr` at 0x0064EF65): the double power of the widened operands, as an f32.
    #[test]
    fn pow_0x0064ef00_is_the_double_power_rounded_to_a_float() {
        for (base, exponent) in [
            (1.1f32, 7.3f32),
            (10.0, 0.37),
            (0.731, -2.9),
            (123.456, 1.5),
            (2.0, 0.1),
            (-2.0, 3.0),
        ] {
            let expected = f64::from(base).powf(f64::from(exponent)) as f32;
            assert_eq!(pow(base, exponent).to_bits(), expected.to_bits(), "{base}^{exponent}");
        }
    }

    /// `ScriptCommand::POW` (0x0064EF00): two floats popped (StackPopFloat at 0x0064EF0E and 0x0064EF2D) and one float pushed
    /// (StackPushFloat at 0x0064EF7C); the cell below the arguments is left as it was.
    #[test]
    fn pow_0x0064ef00_pops_two_floats_and_pushes_one() {
        let stack = run(vec![
            s("below"),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Float(5.0)),
            Op::Action { command: POW, args: 2 },
            Op::Retn,
        ]);
        assert_eq!(stack, [text("below"), Value::Float(25.0)]);
    }

    /// `ScriptCommand::ABS` (0x0064EB80) run on one int: what it pushes.
    fn abs(i: i32) -> Value {
        match &run(vec![
            Op::Const(Value::Int(i)),
            Op::Action { command: ABS, args: 1 },
            Op::Retn,
        ])[..]
        {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// A positive int or zero comes back as it is (x>>31 is 0).
    #[test]
    fn abs_keeps_a_positive_int_or_zero() {
        assert_eq!(abs(0), Value::Int(0));
        assert_eq!(abs(7), Value::Int(7));
        assert_eq!(abs(i32::MAX), Value::Int(i32::MAX));
    }

    /// A negative int comes back negated ((x ^ -1) - -1 at 0x0064EBA7/0x0064EBA9).
    #[test]
    fn abs_negates_a_negative_int() {
        assert_eq!(abs(-1), Value::Int(1));
        assert_eq!(abs(-7), Value::Int(7));
        assert_eq!(abs(-i32::MAX), Value::Int(i32::MAX));
    }

    /// i32::MIN wraps to itself: (0x80000000 ^ -1) + 1 is 0x80000000, with no failure.
    #[test]
    fn abs_of_i32_min_wraps_to_itself() {
        assert_eq!(abs(i32::MIN), Value::Int(i32::MIN));
    }

    /// A top cell that is not an int fails StackPopInteger (0x0064EB92): the command fails (-639) and pushes nothing.
    #[test]
    fn abs_of_a_cell_that_is_not_an_int_fails_and_pushes_nothing() {
        let ops = vec![
            Op::Const(Value::Float(-3.0)),
            Op::Action { command: ABS, args: 1 },
            Op::Retn,
        ];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().contains(&Value::Int(3)));
        assert!(!machine.stack().contains(&Value::Float(3.0)));
    }

    /// `ScriptCommand::COS` (0x0064EC30) run on one float, with a string below it: the whole stack it leaves.
    fn cos_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: COS, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::COS` (0x0064EC30) run on one float: what it pushes.
    fn cos(x: f32) -> f32 {
        match cos_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Cos pops one float (StackPopFloat at 0x0064EC3D) and pushes one float (StackPushFloat at 0x0064EC6B): its cosine
    /// in radians, with no degree conversion. The cell below the argument is left as it was.
    #[test]
    fn cos_0x0064ec30_pushes_the_cosine_in_radians() {
        assert_eq!(cos_stack(0.0), [text("below"), Value::Float(1.0)]);
        assert_eq!(cos(std::f32::consts::PI), -1.0);
        assert!(cos(std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // 90 taken as degrees would be 0; as radians it is cos(90) = -0.448...
        assert!((cos(90.0) + 0.448_073_6).abs() < 1e-6);
    }

    /// The float is loaded onto the x87 (`FLD float` at 0x0064EC51), `_CIcos` takes the cosine in double and the
    /// result is rounded once to a float (`FSTP float` at 0x0064EC59).
    #[test]
    fn cos_0x0064ec30_is_the_double_cosine_rounded_to_a_float() {
        for x in [0.1f32, 0.5, 1.0, 1.234_567, 2.5, 3.0, 10.0, 100.0, -7.77, 1234.5] {
            let expected = f64::from(x).cos() as f32;
            assert_eq!(cos(x).to_bits(), expected.to_bits(), "cos({x})");
        }
    }

    /// A top cell that is not a float, or an empty stack, fails StackPopFloat (0x0064EC3D): the command fails (-0x27F
    /// at 0x0064EC46) and pushes nothing.
    #[test]
    fn cos_0x0064ec30_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        for pushed in [vec![Op::Const(Value::Int(0))], vec![s("0.5")], vec![]] {
            let mut ops = pushed;
            ops.push(Op::Action { command: COS, args: 1 });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// `ScriptCommand::SIN` (0x0064EC90) run on one float, with a string below it: the whole stack it leaves.
    fn sin_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: SIN, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::SIN` (0x0064EC90) run on one float: what it pushes.
    fn sin(x: f32) -> f32 {
        match sin_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Sin pops one float (StackPopFloat at 0x0064EC9D) and pushes one float (StackPushFloat at 0x0064ECCB): its sine
    /// in radians, with no degree conversion. The cell below the argument is left as it was.
    #[test]
    fn sin_0x0064ec90_pushes_the_sine_in_radians() {
        assert_eq!(sin_stack(0.0), [text("below"), Value::Float(0.0)]);
        assert_eq!(sin(std::f32::consts::FRAC_PI_2), 1.0);
        assert!(sin(std::f32::consts::PI).abs() < 1e-6);
        // 90 taken as degrees would be 1; as radians it is sin(90) = 0.893...
        assert!((sin(90.0) - 0.893_996_7).abs() < 1e-6);
    }

    /// The float is loaded onto the x87 (`FLD float` at 0x0064ECB1), `_CIsin` takes the sine in double and the
    /// result is rounded once to a float (`FSTP float` at 0x0064ECB9).
    #[test]
    fn sin_0x0064ec90_is_the_double_sine_rounded_to_a_float() {
        for x in [0.1f32, 0.5, 1.0, 1.234_567, 2.5, 3.0, 10.0, 100.0, -7.77, 1234.5] {
            let expected = f64::from(x).sin() as f32;
            assert_eq!(sin(x).to_bits(), expected.to_bits(), "sin({x})");
        }
    }

    /// Sine is odd: Sin(-x) is -Sin(x), bit for bit.
    #[test]
    fn sin_0x0064ec90_of_a_negated_argument_is_negated() {
        for x in [0.3f32, 1.0, 2.0, 4.5, 60.0] {
            assert_eq!(sin(-x).to_bits(), (-sin(x)).to_bits(), "sin(-{x})");
        }
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064EC9D): the command fails (-0x27F at 0x0064ECA6) and
    /// pushes nothing.
    #[test]
    fn sin_0x0064ec90_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        let ops = vec![Op::Const(Value::Int(0)), Op::Action { command: SIN, args: 1 }, Op::Retn];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
    }

    /// `ScriptCommand::TAN` (0x0064ECF0) run on one float, with a string below it: the whole stack it leaves.
    fn tan_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: TAN, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::TAN` (0x0064ECF0) run on one float: what it pushes.
    fn tan(x: f32) -> f32 {
        match tan_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Tan pops one float (StackPopFloat at 0x0064ECFD) and pushes one float (StackPushFloat at 0x0064ED2B): its
    /// tangent in radians, with no degree conversion. The cell below the argument is left as it was.
    #[test]
    fn tan_0x0064ecf0_pushes_the_tangent_in_radians() {
        assert_eq!(tan_stack(0.0), [text("below"), Value::Float(0.0)]);
        assert!((tan(std::f32::consts::FRAC_PI_4) - 1.0).abs() < 1e-6);
        // 45 taken as degrees would be 1; as radians it is tan(45) = 1.619...
        assert!((tan(45.0) - 1.619_775_2).abs() < 1e-5);
        assert!((tan(1.0) - 1.557_407_7).abs() < 1e-6);
    }

    /// The float is loaded onto the x87 (`FLD float` at 0x0064ED11), `_CItan` takes the tangent in double and the
    /// result is rounded once to a float (`FSTP float` at 0x0064ED19).
    #[test]
    fn tan_0x0064ecf0_is_the_double_tangent_rounded_to_a_float() {
        for x in [0.1f32, 0.5, 1.0, 1.234_567, 1.57, 2.5, 3.0, 10.0, -7.77, 1234.5] {
            let expected = f64::from(x).tan() as f32;
            assert_eq!(tan(x).to_bits(), expected.to_bits(), "tan({x})");
        }
    }

    /// Tangent is odd: Tan(-x) is -Tan(x), bit for bit.
    #[test]
    fn tan_0x0064ecf0_of_a_negated_argument_is_negated() {
        for x in [0.3f32, 1.0, 2.0, 4.5, 60.0] {
            assert_eq!(tan(-x).to_bits(), (-tan(x)).to_bits(), "tan(-{x})");
        }
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064ECFD): the command fails (-0x27F at 0x0064ED06) and
    /// pushes nothing.
    #[test]
    fn tan_0x0064ecf0_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        let ops = vec![Op::Const(Value::Int(0)), Op::Action { command: TAN, args: 1 }, Op::Retn];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
    }

    /// `ScriptCommand::ACOS` (0x0064ED50) run on one float, with a string below it: the whole stack it leaves.
    fn acos_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: ACOS, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::ACOS` (0x0064ED50) run on one float: what it pushes.
    fn acos(x: f32) -> f32 {
        match acos_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Acos pops one float (StackPopFloat at 0x0064ED5D) and pushes one float (StackPushFloat at 0x0064ED8B): its arc
    /// cosine in radians, with no degree conversion. The cell below the argument is left as it was.
    #[test]
    fn acos_0x0064ed50_pushes_the_arc_cosine_in_radians() {
        assert_eq!(acos_stack(1.0), [text("below"), Value::Float(0.0)]);
        assert_eq!(acos(0.0), std::f32::consts::FRAC_PI_2);
        assert_eq!(acos(-1.0), std::f32::consts::PI);
        assert!((acos(0.5) - std::f32::consts::FRAC_PI_3).abs() < 1e-6);
    }

    /// The float is loaded onto the x87 (`FLD float` at 0x0064ED71), `_CIacos` takes the arc cosine in double and the
    /// result is rounded once to a float (`FSTP float` at 0x0064ED79).
    #[test]
    fn acos_0x0064ed50_is_the_double_arc_cosine_rounded_to_a_float() {
        for x in [-0.999f32, -0.7, -0.3, 0.1, 0.25, 0.5, 0.707, 0.9, 0.999_9, 1.0] {
            let expected = f64::from(x).acos() as f32;
            assert_eq!(acos(x).to_bits(), expected.to_bits(), "acos({x})");
        }
    }

    /// Outside [-1, 1] `_CIacos` (0x008E5ED0) has no answer: the float pushed is NaN, not clamped, and the command
    /// does not fail.
    #[test]
    fn acos_0x0064ed50_outside_minus_one_to_one_is_nan() {
        for x in [1.000_1f32, 2.0, -1.5, 100.0] {
            assert!(acos(x).is_nan(), "acos({x})");
        }
    }

    /// A top cell that is not a float, or an empty stack, fails StackPopFloat (0x0064ED5D): the command fails (-0x27F at
    /// 0x0064ED66) and pushes nothing.
    #[test]
    fn acos_0x0064ed50_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Action { command: ACOS, args: 1 },
            Op::Retn,
        ];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
    }

    /// `ScriptCommand::ASIN` (0x0064EDB0) run on one float, with a string below it: the whole stack it leaves.
    fn asin_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: ASIN, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::ASIN` (0x0064EDB0) run on one float: what it pushes.
    fn asin(x: f32) -> f32 {
        match asin_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Asin pops one float (StackPopFloat at 0x0064EDBD) and pushes one float (StackPushFloat at 0x0064EDF9): the arc
    /// sine, in radians, of the argument read as degrees (script.ldf says radians). The cell below is left as it was.
    #[test]
    fn asin_0x0064edb0_pushes_the_arc_sine_of_the_argument_as_degrees() {
        assert_eq!(asin_stack(0.0), [text("below"), Value::Float(0.0)]);
        // 1.0 is one degree, about 0.0174533 radians, whose arc sine is about 0.0174542: not pi/2.
        assert!((asin(1.0) - 0.017_454_2).abs() < 1e-6);
        // 30 degrees is about 0.5236 radians, whose arc sine is about 0.5512.
        assert!((asin(30.0) - 0.551_2).abs() < 1e-3);
    }

    /// The argument times the double at 0x00AF14C0 ([`RADIANS_PER_DEGREE`], `FMUL double` at 0x0064EDD4) is rounded to a
    /// float (`FSTP float` at 0x0064EDDA); `_CIasin` takes the arc sine of that in double, and the result is rounded once
    /// more to a float (`FSTP float` at 0x0064EDE7).
    #[test]
    fn asin_0x0064edb0_rounds_the_radians_then_the_double_arc_sine_to_floats() {
        for x in [0.1f32, 0.5, 1.0, 7.5, 12.345, 30.0, 45.0, -20.0, 55.0, 57.0] {
            let radians = (f64::from(x) * RADIANS_PER_DEGREE) as f32;
            let expected = f64::from(radians).asin() as f32;
            assert_eq!(asin(x).to_bits(), expected.to_bits(), "asin({x})");
        }
    }

    /// Arc sine is odd, and so is the product with the factor: Asin(-x) is -Asin(x), bit for bit.
    #[test]
    fn asin_0x0064edb0_of_a_negated_argument_is_negated() {
        for x in [0.3f32, 1.0, 10.0, 45.0, 57.0] {
            assert_eq!(asin(-x).to_bits(), (-asin(x)).to_bits(), "asin(-{x})");
        }
    }

    /// Past about 57.3 (degrees) the radians leave [-1, 1]: `_CIasin` (0x008E8AC0) has no answer and the float pushed
    /// is NaN, not clamped, and the command does not fail.
    #[test]
    fn asin_0x0064edb0_past_one_radian_is_nan() {
        for x in [58.0f32, 90.0, -60.0, 1000.0] {
            assert!(asin(x).is_nan(), "asin({x})");
        }
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064EDBD): the command fails (-0x27F at 0x0064EDC6) and
    /// pushes nothing.
    #[test]
    fn asin_0x0064edb0_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Action { command: ASIN, args: 1 },
            Op::Retn,
        ];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
    }

    /// `ScriptCommand::ATAN` (0x0064EE20) run on one float, with a string below it: the whole stack it leaves.
    fn atan_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: ATAN, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::ATAN` (0x0064EE20) run on one float: what it pushes.
    fn atan(x: f32) -> f32 {
        match atan_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Atan pops one float (StackPopFloat at 0x0064EE2D) and pushes one float (StackPushFloat at 0x0064EE69): the arc
    /// tangent, in radians, of the argument read as degrees (script.ldf says radians). 45 is about 0.7854 radians, whose
    /// arc tangent is about 0.6658: not pi/4, not 1. The cell below is left as it was.
    #[test]
    fn atan_0x0064ee20_pushes_the_arc_tangent_of_the_argument_as_degrees() {
        assert!((atan(45.0) - 0.665_773_8).abs() < 1e-6);
        assert!((atan(1.0) - 0.017_451_5).abs() < 1e-6);
        match atan_stack(45.0).as_slice() {
            [below, Value::Float(_)] => assert_eq!(*below, text("below")),
            other => panic!("{other:?}"),
        }
    }

    /// Atan(0) is 0, and arc tangent is odd as the product with the factor is: Atan(-x) is -Atan(x), bit for bit.
    #[test]
    fn atan_0x0064ee20_of_zero_is_zero_and_of_a_negated_argument_is_negated() {
        assert_eq!(atan_stack(0.0), [text("below"), Value::Float(0.0)]);
        for x in [0.3f32, 1.0, 10.0, 45.0, 90.0, 1.0e6] {
            assert_eq!(atan(-x).to_bits(), (-atan(x)).to_bits(), "atan(-{x})");
        }
    }

    /// The argument times the double at 0x00AF14C0 ([`RADIANS_PER_DEGREE`], `FMUL double` at 0x0064EE44, not pi/180) is
    /// rounded to a float (`FSTP float` at 0x0064EE4A); `_CIatan` (0x008E9FD0) takes the arc tangent of that in double,
    /// and the result is rounded once more to a float (`FSTP float` at 0x0064EE57). Large arguments too: no clamp.
    #[test]
    fn atan_0x0064ee20_rounds_the_radians_then_the_double_arc_tangent_to_floats() {
        for x in [
            0.1f32, 0.5, 1.0, 7.5, 12.345, 30.0, 45.0, -20.0, 89.0, 90.0, 1000.0, 1.0e6,
        ] {
            let radians = (f64::from(x) * RADIANS_PER_DEGREE) as f32;
            let expected = f64::from(radians).atan() as f32;
            assert_eq!(atan(x).to_bits(), expected.to_bits(), "atan({x})");
        }
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064EE2D): the command fails (-0x27F at 0x0064EE36) and
    /// pushes nothing.
    #[test]
    fn atan_0x0064ee20_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        for below in [Value::Int(0), text("x")] {
            let ops = vec![Op::Const(below), Op::Action { command: ATAN, args: 1 }, Op::Retn];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// `ScriptCommand::LOG` (0x0064EE90) run on one float, with a string below it: the whole stack it leaves.
    fn log_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: LOG, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::LOG` (0x0064EE90) run on one float: what it pushes.
    fn log(x: f32) -> f32 {
        match log_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Log of a positive argument is the natural log (`_CIlog` at 0x0064EEC6), not base 10.
    #[test]
    fn log_0x0064ee90_pushes_the_natural_log_of_a_positive_argument() {
        assert_eq!(log(1.0), 0.0);
        assert!((log(std::f32::consts::E) - 1.0).abs() < 1e-6);
        assert!((log(100.0) - 4.605_17).abs() < 1e-5);
        assert!((log(0.5) + std::f32::consts::LN_2).abs() < 1e-6);
    }

    /// `_CIlog` takes the log of the float in double and the result is rounded once to a float (`FSTP float` at
    /// 0x0064EECB): bit for bit, subnormals, the largest float and +infinity too.
    #[test]
    fn log_0x0064ee90_rounds_the_double_natural_log_once_to_a_float() {
        for x in [
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            1.0e-10,
            0.1,
            0.3,
            0.7,
            2.0,
            3.0,
            7.25,
            12.345,
            1000.0,
            123_456.79,
            1.0e30,
            f32::MAX,
        ] {
            let expected = f64::from(x).ln() as f32;
            assert_eq!(log(x).to_bits(), expected.to_bits(), "log({x})");
        }
        assert_eq!(log(f32::INFINITY), f32::INFINITY);
    }

    /// `FCOM` against 0 and `TEST AH,0x41` (0x0064EEC1) skip the log for an argument less than or equal to 0: the 0.0 of
    /// `FLDZ`/`FST` (0x0064EEB2) is pushed, not -infinity or NaN.
    #[test]
    fn log_0x0064ee90_of_zero_or_a_negative_argument_is_zero() {
        for x in [0.0f32, -0.0, -1.0, -0.5, -1000.0, f32::NEG_INFINITY] {
            assert_eq!(log(x).to_bits(), 0.0f32.to_bits(), "log({x})");
        }
    }

    /// A NaN compares unordered, which sets C0 and C3: `TEST AH,0x41` skips the log and 0.0 is pushed.
    #[test]
    fn log_0x0064ee90_of_a_nan_is_zero() {
        assert_eq!(log(f32::NAN).to_bits(), 0.0f32.to_bits());
        assert_eq!(log(-f32::NAN).to_bits(), 0.0f32.to_bits());
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064EE9E): the command fails (-0x27F at 0x0064EEA7) and
    /// pushes nothing.
    #[test]
    fn log_0x0064ee90_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        for below in [Value::Int(1), text("x")] {
            let ops = vec![Op::Const(below), Op::Action { command: LOG, args: 1 }, Op::Retn];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// Log pops its one float and pushes one float: the cell below is left as it was, in either branch.
    #[test]
    fn log_0x0064ee90_pushes_one_float_and_leaves_the_cell_below() {
        assert_eq!(log_stack(1.0), [text("below"), Value::Float(0.0)]);
        assert_eq!(log_stack(-3.0), [text("below"), Value::Float(0.0)]);
    }

    /// `ScriptCommand::SQRT` (0x0064EFA0) run on one float, with a string below it: the whole stack it leaves.
    fn sqrt_stack(x: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Action { command: SQRT, args: 1 },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::SQRT` (0x0064EFA0) run on one float: what it pushes.
    fn sqrt(x: f32) -> f32 {
        match sqrt_stack(x).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Sqrt of a positive argument is its square root (`_CIsqrt` at 0x0064EFD3).
    #[test]
    fn sqrt_0x0064efa0_pushes_the_square_root_of_a_positive_argument() {
        assert_eq!(sqrt(4.0), 2.0);
        assert_eq!(sqrt(0.25), 0.5);
        assert_eq!(sqrt(1.0), 1.0);
        assert!((sqrt(2.0) - std::f32::consts::SQRT_2).abs() < 1e-6);
    }

    /// `_CIsqrt` takes the root of the float in double and the result is rounded once to a float (`FSTP float` at
    /// 0x0064EFD8): bit for bit, subnormals, the largest float and +infinity too.
    #[test]
    fn sqrt_0x0064efa0_rounds_the_double_square_root_once_to_a_float() {
        for x in [
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            1.0e-10,
            0.1,
            0.3,
            2.0,
            3.0,
            7.25,
            12.345,
            1000.0,
            123_456.79,
            1.0e30,
            f32::MAX,
        ] {
            let expected = f64::from(x).sqrt() as f32;
            assert_eq!(sqrt(x).to_bits(), expected.to_bits(), "sqrt({x})");
        }
        assert_eq!(sqrt(f32::INFINITY), f32::INFINITY);
    }

    /// `FCOM` against 0 and `TEST AH,0x41` (0x0064EFCC) skip the root for an argument less than or equal to 0: the 0.0 of
    /// `FLDZ` (0x0064EFC2) is pushed, not NaN, and -0.0 gives +0.0.
    #[test]
    fn sqrt_0x0064efa0_of_zero_or_a_negative_argument_is_zero() {
        for x in [0.0f32, -0.0, -1.0, -4.0, -1000.0, f32::NEG_INFINITY] {
            assert_eq!(sqrt(x).to_bits(), 0.0f32.to_bits(), "sqrt({x})");
        }
    }

    /// A NaN compares unordered, which sets C0 and C3: `TEST AH,0x41` skips the root and 0.0 is pushed.
    #[test]
    fn sqrt_0x0064efa0_of_a_nan_is_zero() {
        assert_eq!(sqrt(f32::NAN).to_bits(), 0.0f32.to_bits());
        assert_eq!(sqrt(-f32::NAN).to_bits(), 0.0f32.to_bits());
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064EFAE): the command fails (-0x27F at 0x0064EFB7) and
    /// pushes nothing.
    #[test]
    fn sqrt_0x0064efa0_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        for below in [Value::Int(4), text("x")] {
            let ops = vec![Op::Const(below), Op::Action { command: SQRT, args: 1 }, Op::Retn];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// Sqrt pops its one float and pushes one float: the cell below is left as it was, in either branch.
    #[test]
    fn sqrt_0x0064efa0_pushes_one_float_and_leaves_the_cell_below() {
        assert_eq!(sqrt_stack(9.0), [text("below"), Value::Float(3.0)]);
        assert_eq!(sqrt_stack(-9.0), [text("below"), Value::Float(0.0)]);
    }

    /// `ScriptCommand::ISVECTOREMPTY` (0x0064F010) run on one vector, with a string below it: the whole stack it leaves.
    fn is_vector_empty_stack(x: f32, y: f32, z: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(y)),
            Op::Const(Value::Float(z)),
            Op::Action {
                command: IS_VECTOR_EMPTY,
                args: 1,
            },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::ISVECTOREMPTY` (0x0064F010) run on one vector: the int it pushes.
    fn is_vector_empty(x: f32, y: f32, z: f32) -> i32 {
        match is_vector_empty_stack(x, y, z).as_slice() {
            [_, Value::Int(i)] => *i,
            other => panic!("{other:?}"),
        }
    }

    /// Each component compared with 0 by `FCOM` sets C3 alone when equal, so `TEST AH,0x44 / JP` (0x0064F050, 0x0064F05B,
    /// 0x0064F066) falls through and 1 is pushed: (0, 0, 0), and -0.0 equals 0 in any component.
    #[test]
    fn is_vector_empty_0x0064f010_of_zeros_is_one_and_negative_zero_counts() {
        assert_eq!(is_vector_empty(0.0, 0.0, 0.0), 1);
        assert_eq!(is_vector_empty(-0.0, 0.0, 0.0), 1);
        assert_eq!(is_vector_empty(0.0, -0.0, 0.0), 1);
        assert_eq!(is_vector_empty(0.0, 0.0, -0.0), 1);
        assert_eq!(is_vector_empty(-0.0, -0.0, -0.0), 1);
    }

    /// No tolerance: any component other than 0, however small or large, in x, y or z, pushes 0.
    #[test]
    fn is_vector_empty_0x0064f010_of_any_non_zero_component_is_zero() {
        for c in [f32::from_bits(1), 1.0e-30, -1.0e-30, 1.0e-6, 1.0, -5.0, f32::MAX] {
            assert_eq!(is_vector_empty(c, 0.0, 0.0), 0, "x = {c}");
            assert_eq!(is_vector_empty(0.0, c, 0.0), 0, "y = {c}");
            assert_eq!(is_vector_empty(0.0, 0.0, c), 0, "z = {c}");
        }
        assert_eq!(is_vector_empty(1.0, 2.0, 3.0), 0);
    }

    /// A NaN compares unordered, setting C3 and C2: the parity is even, `JP` is taken and 0 is pushed. An infinity is
    /// not 0 either.
    #[test]
    fn is_vector_empty_0x0064f010_of_a_nan_or_infinite_component_is_zero() {
        for c in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(is_vector_empty(c, 0.0, 0.0), 0, "x = {c}");
            assert_eq!(is_vector_empty(0.0, c, 0.0), 0, "y = {c}");
            assert_eq!(is_vector_empty(0.0, 0.0, c), 0, "z = {c}");
        }
    }

    /// The answer is an int cell (StackPushInteger at 0x0064F078) in place of the vector's three floats; the cell below is
    /// left as it was.
    #[test]
    fn is_vector_empty_0x0064f010_pushes_one_int_and_leaves_the_cell_below() {
        assert_eq!(is_vector_empty_stack(0.0, 0.0, 0.0), [text("below"), Value::Int(1)]);
        assert_eq!(is_vector_empty_stack(0.0, 2.0, 0.0), [text("below"), Value::Int(0)]);
    }

    /// A top that is not a vector fails StackPopVector (0x0064F030): the command fails (-0x27F at 0x0064F039) and pushes
    /// no int.
    #[test]
    fn is_vector_empty_0x0064f010_of_cells_that_are_not_a_vector_fails_and_pushes_nothing() {
        for top in [Value::Int(0), text("0 0 0")] {
            let ops = vec![
                Op::Const(top),
                Op::Action {
                    command: IS_VECTOR_EMPTY,
                    args: 1,
                },
                Op::Retn,
            ];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Int(_))));
        }
    }

    /// `ScriptCommand::GETVECTORMAGNITUDE` (0x0064F120) run on one vector, with a string below it: the whole stack.
    fn vector_magnitude_stack(x: f32, y: f32, z: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(y)),
            Op::Const(Value::Float(z)),
            Op::Action {
                command: GET_VECTOR_MAGNITUDE,
                args: 1,
            },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::GETVECTORMAGNITUDE` (0x0064F120) run on one vector: the float it pushes.
    fn vector_magnitude(x: f32, y: f32, z: f32) -> f32 {
        match vector_magnitude_stack(x, y, z).as_slice() {
            [_, Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// GetVectorMagnitude pushes the Euclidean length; the components' signs do not matter.
    #[test]
    fn get_vector_magnitude_0x0064f120_pushes_the_length() {
        assert_eq!(vector_magnitude(3.0, 4.0, 0.0), 5.0);
        assert_eq!(vector_magnitude(1.0, 2.0, 2.0), 3.0);
        assert_eq!(vector_magnitude(0.0, 0.0, 0.0), 0.0);
        assert_eq!(vector_magnitude(-3.0, 0.0, -4.0), 5.0);
        assert_eq!(vector_magnitude(0.0, -7.0, 0.0), 7.0);
    }

    /// The squares are summed in double, x*x + y*y first (`FADDP` at 0x0064F16C) and z*z then (0x0064F170), the sum
    /// stored as a float (0x0064F172), its root taken in double (`_CIsqrt` at 0x0064F17A) and stored as a float
    /// (0x0064F17F): bit for bit.
    #[test]
    fn get_vector_magnitude_0x0064f120_rounds_the_squared_sum_then_the_root_to_floats() {
        for [x, y, z] in [
            [1.0f32, 1.0, 1.0],
            [0.1, 0.2, 0.3],
            [1.0e7, 1.0, 3.0],
            [12.345, -6.789, 0.001],
            [16_777_215.0, 16_777_213.0, 0.5],
            [1.0e-3, 2.5e3, -7.0e-4],
            [3.3e18, 1.1e18, 2.2e18],
        ] {
            let [dx, dy, dz] = [x, y, z].map(f64::from);
            let squared = ((dx * dx + dy * dy) + dz * dz) as f32;
            let expected = f64::from(squared).sqrt() as f32;
            assert_eq!(
                vector_magnitude(x, y, z).to_bits(),
                expected.to_bits(),
                "({x}, {y}, {z})"
            );
        }
    }

    /// The squared sum is stored as a float before the root (0x0064F172): past f32::MAX it is +infinity, though the
    /// length would fit, and below the smallest float it is 0.
    #[test]
    fn get_vector_magnitude_0x0064f120_squared_sum_overflows_and_underflows_as_a_float() {
        assert_eq!(vector_magnitude(1.0e20, 0.0, 0.0), f32::INFINITY);
        assert_eq!(vector_magnitude(0.0, 0.0, -1.0e20), f32::INFINITY);
        assert_eq!(vector_magnitude(1.0e-30, 0.0, 0.0), 0.0);
        assert_eq!(vector_magnitude(1.0e-30, 1.0e-30, 1.0e-30), 0.0);
    }

    /// No guard: a NaN component pushes NaN, an infinite one +infinity.
    #[test]
    fn get_vector_magnitude_0x0064f120_of_a_nan_is_nan_and_of_an_infinity_is_infinity() {
        assert!(vector_magnitude(f32::NAN, 0.0, 0.0).is_nan());
        assert!(vector_magnitude(1.0, 2.0, f32::NAN).is_nan());
        assert_eq!(vector_magnitude(0.0, f32::NEG_INFINITY, 0.0), f32::INFINITY);
    }

    /// One float cell replaces the vector's three; the cell below is left as it was.
    #[test]
    fn get_vector_magnitude_0x0064f120_pushes_one_float_and_leaves_the_cell_below() {
        assert_eq!(
            vector_magnitude_stack(3.0, 4.0, 0.0),
            [text("below"), Value::Float(5.0)]
        );
    }

    /// A top that is not a vector fails StackPopVector (0x0064F142): the command fails (-0x27F at 0x0064F14B) and pushes
    /// nothing.
    #[test]
    fn get_vector_magnitude_0x0064f120_of_cells_that_are_not_a_vector_fails_and_pushes_nothing() {
        for top in [Value::Int(0), text("3 4 0")] {
            let ops = vec![
                Op::Const(top),
                Op::Action {
                    command: GET_VECTOR_MAGNITUDE,
                    args: 1,
                },
                Op::Retn,
            ];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// `ScriptCommand::GETVECTORNORMALIZE` (0x0064F1B0) run on one vector, with a string below it: the whole stack.
    fn vector_normalize_stack(x: f32, y: f32, z: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(y)),
            Op::Const(Value::Float(z)),
            Op::Action {
                command: GET_VECTOR_NORMALIZE,
                args: 1,
            },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::GETVECTORNORMALIZE` (0x0064F1B0) run on one vector: the vector it pushes.
    fn vector_normalize(x: f32, y: f32, z: f32) -> [f32; 3] {
        match vector_normalize_stack(x, y, z).as_slice() {
            [_, Value::Float(a), Value::Float(b), Value::Float(c)] => [*a, *b, *c],
            other => panic!("{other:?}"),
        }
    }

    /// x, y and z all non-zero: the unit vector of `Vector3::Normalized` (0x00451A30, called at 0x0064F21B), each component
    /// times the float reciprocal of the length.
    #[test]
    fn get_vector_normalize_0x0064f1b0_of_all_non_zero_components_is_the_unit_vector() {
        let k = 1.0f32 / 13.0;
        assert_eq!(vector_normalize(3.0, 4.0, 12.0), [k * 3.0, k * 4.0, k * 12.0]);
        assert_eq!(vector_normalize(-3.0, 4.0, -12.0), [k * -3.0, k * 4.0, k * -12.0]);
        let third = 1.0f32 / 3.0;
        assert_eq!(vector_normalize(2.0, 2.0, 1.0), [third * 2.0, third * 2.0, third]);
    }

    /// Any one component exactly 0 skips the normalize (0x0064F1FA, 0x0064F205, 0x0064F210): the zero vector is pushed,
    /// so (3, 4, 0) is (0, 0, 0), not (0.6, 0.8, 0).
    #[test]
    fn get_vector_normalize_0x0064f1b0_of_any_zero_component_is_the_zero_vector() {
        assert_eq!(vector_normalize(3.0, 4.0, 0.0), [0.0; 3]);
        assert_eq!(vector_normalize(0.0, 1.0, 1.0), [0.0; 3]);
        assert_eq!(vector_normalize(1.0, 0.0, 1.0), [0.0; 3]);
        assert_eq!(vector_normalize(0.0, 0.0, 0.0), [0.0; 3]);
    }

    /// `FCOM` finds -0.0 equal to 0: (-0.0, 1, 1) and the like push the zero vector.
    #[test]
    fn get_vector_normalize_0x0064f1b0_counts_negative_zero_as_zero() {
        assert_eq!(vector_normalize(-0.0, 1.0, 1.0), [0.0; 3]);
        assert_eq!(vector_normalize(1.0, -0.0, 1.0), [0.0; 3]);
        assert_eq!(vector_normalize(1.0, 1.0, -0.0), [0.0; 3]);
    }

    /// A NaN compares unordered (C3, C2, C0 set; `TEST AH,0x44` even, `JNP` not taken): it is not zero, the vector goes to
    /// Normalized, whose NaN squared length is scaled, so the components come out NaN.
    #[test]
    fn get_vector_normalize_0x0064f1b0_of_a_nan_component_normalizes_to_nans() {
        for v in [
            vector_normalize(f32::NAN, 1.0, 1.0),
            vector_normalize(1.0, 1.0, f32::NAN),
        ] {
            assert!(v.iter().all(|c| c.is_nan()), "{v:?}");
        }
    }

    /// All components non-zero but the squared length at or under `NO_DIRECTION_SQUARED`: Normalized answers (1, 0, 0).
    #[test]
    fn get_vector_normalize_0x0064f1b0_of_a_tiny_non_zero_vector_is_the_x_axis() {
        let c = 1.0e-4;
        assert!(3.0 * c * c <= crate::math::NO_DIRECTION_SQUARED);
        assert_eq!(vector_normalize(c, c, c), [1.0, 0.0, 0.0]);
        assert_eq!(vector_normalize(-c, c, -c), [1.0, 0.0, 0.0]);
    }

    /// One vector (three float cells) replaces the one popped, in either branch; the cell below is left as it was.
    #[test]
    fn get_vector_normalize_0x0064f1b0_pushes_one_vector_and_leaves_the_cell_below() {
        let k = 1.0f32 / 13.0;
        assert_eq!(
            vector_normalize_stack(3.0, 4.0, 12.0),
            [
                text("below"),
                Value::Float(k * 3.0),
                Value::Float(k * 4.0),
                Value::Float(k * 12.0)
            ]
        );
        assert_eq!(
            vector_normalize_stack(3.0, 4.0, 0.0),
            [text("below"), Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)]
        );
    }

    /// A top that is not a vector fails StackPopVector (0x0064F1DC): the command fails (-0x27F at 0x0064F1E5) and pushes
    /// nothing.
    #[test]
    fn get_vector_normalize_0x0064f1b0_of_cells_that_are_not_a_vector_fails_and_pushes_nothing() {
        for top in [Value::Int(0), text("3 4 12")] {
            let ops = vec![
                Op::Const(top),
                Op::Action {
                    command: GET_VECTOR_NORMALIZE,
                    args: 1,
                },
                Op::Retn,
            ];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// `ScriptCommand::ANGLETOVECTOR` (0x0064F260) run on one float, with a string below it: the whole stack.
    fn angle_to_vector_stack(degrees: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(degrees)),
            Op::Action {
                command: ANGLE_TO_VECTOR,
                args: 1,
            },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::ANGLETOVECTOR` (0x0064F260) run on one float: the vector it pushes.
    fn angle_to_vector(degrees: f32) -> [f32; 3] {
        match angle_to_vector_stack(degrees).as_slice() {
            [_, Value::Float(x), Value::Float(y), Value::Float(z)] => [*x, *y, *z],
            other => panic!("{other:?}"),
        }
    }

    /// (sin a', cos a', 0) of a' = -angle * k: 0 degrees is +Y, 90 is -X, 180 is -Y, -90 is +X (counter-clockwise from +Y).
    #[test]
    fn angle_to_vector_0x0064f260_turns_counter_clockwise_from_plus_y() {
        // Within 1e-5: the exe's degrees-to-radians factor (0x00AF14C0) is not quite pi/180, so 90 degrees is off the axis
        // by about 1.2e-6 and 270 by about 3.6e-6.
        let near = |[x, y, z]: [f32; 3], [ex, ey, ez]: [f32; 3]| {
            (x - ex).abs() < 1e-5 && (y - ey).abs() < 1e-5 && (z - ez).abs() < 1e-5
        };
        assert_eq!(angle_to_vector(0.0), [-0.0, 1.0, 0.0]);
        for (degrees, expected) in [
            (90.0, [-1.0, 0.0, 0.0]),
            (180.0, [0.0, -1.0, 0.0]),
            (-90.0, [1.0, 0.0, 0.0]),
            (270.0, [1.0, 0.0, 0.0]),
            (
                45.0,
                [-std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2, 0.0],
            ),
        ] {
            let v = angle_to_vector(degrees);
            assert!(near(v, expected), "{degrees}: {v:?}");
        }
    }

    /// The product -angle * `RADIANS_PER_DEGREE` (0x00AF14C0) is stored as a float (0x0064F2B4) before `FSINCOS`; the sine
    /// and cosine are each stored as a float: bit for bit.
    #[test]
    fn angle_to_vector_0x0064f260_rounds_the_radians_to_a_float_before_fsincos() {
        for degrees in [1.0f32, 10.0, 33.3, 91.7, 359.9, -12.5, 720.25] {
            let a = f64::from((-f64::from(degrees) * RADIANS_PER_DEGREE) as f32);
            let expected = [a.sin() as f32, a.cos() as f32, 0.0];
            assert_eq!(
                angle_to_vector(degrees).map(f32::to_bits),
                expected.map(f32::to_bits),
                "{degrees}"
            );
        }
    }

    /// The z is always 0.0 (`FLDZ` at 0x0064F2E5).
    #[test]
    fn angle_to_vector_0x0064f260_z_is_always_zero() {
        for degrees in [0.0f32, 30.0, -45.0, 90.0, 1000.0, f32::NAN, f32::INFINITY] {
            assert_eq!(angle_to_vector(degrees)[2].to_bits(), 0.0f32.to_bits(), "{degrees}");
        }
    }

    /// One float popped, one vector (three float cells) pushed; the cell below is left as it was.
    #[test]
    fn angle_to_vector_0x0064f260_pushes_one_vector_and_leaves_the_cell_below() {
        let stack = angle_to_vector_stack(0.0);
        assert_eq!(stack.len(), 4, "{stack:?}");
        assert_eq!(stack[0], text("below"));
        assert_eq!(stack[2], Value::Float(1.0));
        assert_eq!(stack[3], Value::Float(0.0));
    }

    /// A top that is not a float fails StackPopFloat (0x0064F283): the command fails (-0x27F at 0x0064F28C) and pushes
    /// no vector.
    #[test]
    fn angle_to_vector_0x0064f260_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        for top in [Value::Int(90), text("90")] {
            let ops = vec![
                Op::Const(top),
                Op::Action {
                    command: ANGLE_TO_VECTOR,
                    args: 1,
                },
                Op::Retn,
            ];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// `ScriptCommand::VECTORTOANGLE` (0x0064F310) run on one vector, with a string below it: the whole stack.
    fn vector_to_angle_stack(x: f32, y: f32, z: f32) -> Vec<Value> {
        run(vec![
            s("below"),
            Op::Const(Value::Float(x)),
            Op::Const(Value::Float(y)),
            Op::Const(Value::Float(z)),
            Op::Action {
                command: VECTOR_TO_ANGLE,
                args: 1,
            },
            Op::Retn,
        ])
    }

    /// `ScriptCommand::VECTORTOANGLE` (0x0064F310) run on one vector: the float it pushes.
    fn vector_to_angle(x: f32, y: f32, z: f32) -> f32 {
        match vector_to_angle_stack(x, y, z).as_slice() {
            [_, Value::Float(a)] => *a,
            other => panic!("{other:?}"),
        }
    }

    /// The bearing counter-clockwise from +Y in degrees: +Y is 0, -X is 90, +X is -90, -Y is 180.
    #[test]
    fn vector_to_angle_0x0064f310_is_the_bearing_counter_clockwise_from_plus_y() {
        assert_eq!(vector_to_angle(0.0, 1.0, 0.0), 0.0);
        for ([x, y], expected) in [
            ([-1.0, 0.0], 90.0),
            ([1.0, 0.0], -90.0),
            ([-0.0, -1.0], 180.0),
            ([-2.0, 2.0], 45.0),
        ] {
            let a = vector_to_angle(x, y, 0.0);
            assert!((a - expected).abs() < 1e-3, "({x}, {y}): {a}");
        }
    }

    /// The range is -180 to 180, not 0..360: anything on the +X side of +Y is negative. Straight back the sign is x's: the
    /// x is negated (`FCHS` at 0x004EE576), so a +0.0 x is -0.0 to the atan2 (0x008E893A) and answers -180, a -0.0 x +180.
    #[test]
    fn vector_to_angle_0x0064f310_ranges_over_minus_180_to_180() {
        for [x, y] in [[1.0f32, 1.0], [1.0, -1.0], [0.1, -1.0], [3.0, 0.5]] {
            assert!(vector_to_angle(x, y, 0.0) < 0.0, "({x}, {y})");
        }
        assert!((vector_to_angle(-1.0, -1.0, 0.0) - 135.0).abs() < 1e-3);
        assert!((vector_to_angle(1.0, -1.0, 0.0) + 135.0).abs() < 1e-3);
        let back = vector_to_angle(0.0, -1.0, 0.0);
        assert!((back + 180.0).abs() < 1e-3, "{back}");
        let back = vector_to_angle(-0.0, -1.0, 0.0);
        assert!((back - 180.0).abs() < 1e-3, "{back}");
    }

    /// `Vector3::ToAngle` (0x004EE570) of the normalized vector (0x00451A30): atan2(-x, y) stored as a float (0x004EE580),
    /// times `DEGREES_PER_RADIAN` (0x00AF0E50) stored as a float again: bit for bit.
    #[test]
    fn vector_to_angle_0x0064f310_rounds_the_radians_then_the_degrees_to_floats() {
        use crate::math::angle::DEGREES_PER_RADIAN;
        for [x, y, z] in [
            [0.3f32, 0.7, 0.0],
            [-1.7, 2.9, 0.4],
            [12.345, -6.789, 1.0],
            [-0.001, -5.0, 0.0],
            [7.0, 0.01, -3.0],
            [-123.4, 56.7, 8.9],
        ] {
            let n = Vec3::new(x, y, z).normalized();
            let radians = f64::from(-n.x).atan2(f64::from(n.y)) as f32;
            let expected = (f64::from(radians) * DEGREES_PER_RADIAN) as f32;
            assert_eq!(
                vector_to_angle(x, y, z).to_bits(),
                expected.to_bits(),
                "({x}, {y}, {z})"
            );
        }
    }

    /// The z only scales the normalized vector: the bearing is that of x and y.
    #[test]
    fn vector_to_angle_0x0064f310_ignores_z_but_for_the_length() {
        assert_eq!(vector_to_angle(-1.0, 0.0, 5.0), vector_to_angle(-1.0, 0.0, 0.0));
        assert_eq!(vector_to_angle(0.0, 1.0, -9.0), 0.0);
        assert!((vector_to_angle(-2.0, 2.0, 100.0) - 45.0).abs() < 1e-3);
    }

    /// A vector whose squared length is `NO_DIRECTION_SQUARED` or under normalizes to (1, 0, 0) (0x00451A30), whose bearing
    /// is -90: the zero vector too, and a short one pointing anywhere.
    #[test]
    fn vector_to_angle_0x0064f310_of_a_vector_too_short_to_normalize_is_minus_90() {
        let c = 1.0e-4f32;
        assert!(c * c <= crate::math::NO_DIRECTION_SQUARED);
        let x_axis = vector_to_angle(1.0, 0.0, 0.0);
        assert!((x_axis + 90.0).abs() < 1e-3, "{x_axis}");
        assert_eq!(vector_to_angle(0.0, 0.0, 0.0), x_axis);
        assert_eq!(vector_to_angle(0.0, c, 0.0), x_axis);
        assert_eq!(vector_to_angle(-c, 0.0, 0.0), x_axis);
    }

    /// One float cell replaces the vector's three; the cell below is left as it was.
    #[test]
    fn vector_to_angle_0x0064f310_pushes_one_float_and_leaves_the_cell_below() {
        assert_eq!(vector_to_angle_stack(0.0, 1.0, 0.0), [text("below"), Value::Float(0.0)]);
    }

    /// A top that is not a vector fails StackPopVector (0x0064F332): the command fails (-0x27F at 0x0064F33B) and pushes
    /// no float.
    #[test]
    fn vector_to_angle_0x0064f310_of_cells_that_are_not_a_vector_fails_and_pushes_nothing() {
        for top in [Value::Int(0), text("0 1 0")] {
            let ops = vec![
                Op::Const(top),
                Op::Action {
                    command: VECTOR_TO_ANGLE,
                    args: 1,
                },
                Op::Retn,
            ];
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
        }
    }

    /// `ScriptCommand::FABS` (0x0064EBD0) run on one float: what it pushes.
    fn fabs(f: f32) -> f32 {
        match run(vec![
            Op::Const(Value::Float(f)),
            Op::Action { command: FABS, args: 1 },
            Op::Retn,
        ])[..]
        {
            [Value::Float(r)] => r,
            ref other => panic!("{other:?}"),
        }
    }

    /// A positive float or 0.0 comes back as it is.
    #[test]
    fn fabs_keeps_a_positive_float_or_zero() {
        assert_eq!(fabs(0.0).to_bits(), 0.0_f32.to_bits());
        assert_eq!(fabs(2.5), 2.5);
        assert_eq!(fabs(f32::MAX), f32::MAX);
    }

    /// A negative float comes back negated.
    #[test]
    fn fabs_negates_a_negative_float() {
        assert_eq!(fabs(-2.5), 2.5);
        assert_eq!(fabs(-f32::MAX), f32::MAX);
        assert_eq!(fabs(-f32::MIN_POSITIVE), f32::MIN_POSITIVE);
    }

    /// The x87 FABS (0x0064EBFB) clears the sign bit: -0.0 is +0.0 and -infinity is +infinity.
    #[test]
    fn fabs_clears_the_sign_of_negative_zero_and_infinity() {
        assert_eq!(fabs(-0.0).to_bits(), 0.0_f32.to_bits());
        assert_eq!(fabs(f32::NEG_INFINITY), f32::INFINITY);
        assert!(fabs(-f32::NAN).is_sign_positive());
    }

    /// A top cell that is not a float fails StackPopFloat (0x0064EBE4): the command fails (-639) and pushes nothing.
    #[test]
    fn fabs_of_a_cell_that_is_not_a_float_fails_and_pushes_nothing() {
        let ops = vec![
            Op::Const(Value::Int(-3)),
            Op::Action { command: FABS, args: 1 },
            Op::Retn,
        ];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().contains(&Value::Float(3.0)));
        assert!(!machine.stack().contains(&Value::Int(3)));
    }

    /// `ScriptCommand::POW` (0x0064EF00): a failed StackPopFloat, the first (`JNZ` at 0x0064EF15 not taken) or the second
    /// (`JZ 0x0064ef17` at 0x0064EF34), fails the command (-639 at 0x0064EF17) before anything is pushed.
    #[test]
    fn pow_0x0064ef00_a_failed_pop_fails_and_pushes_nothing() {
        for cells in [
            vec![Value::Float(2.0), Value::Int(3)],
            vec![Value::Int(2), Value::Float(3.0)],
            vec![Value::Float(3.0)],
        ] {
            let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
            ops.push(Op::Action { command: POW, args: 2 });
            ops.push(Op::Retn);
            let mut world = World::default();
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            // 2^3 and 3^2: neither power was pushed.
            assert!(!machine.stack().contains(&Value::Float(8.0)));
            assert!(!machine.stack().contains(&Value::Float(9.0)));
        }
    }

    /// `ForScript_StringToFloat` (0x004C09D0, the CRT's `wcstod` at 0x008E84B5) skips the blanks before a number.
    #[test]
    fn string_to_float_0x004c09d0_skips_leading_blanks() {
        assert_eq!(wcstod_f32(" \t\n\r\u{b}\u{c}3.25"), 3.25);
    }

    /// `ForScript_StringToFloat` (0x004C09D0): the longest number the text starts with is read and what follows it ignored.
    #[test]
    fn string_to_float_0x004c09d0_reads_the_number_and_ignores_junk() {
        assert_eq!(wcstod_f32("2.5e0 metres"), 2.5);
        assert_eq!(wcstod_f32("12.75.5"), 12.75);
        assert_eq!(wcstod_f32("7."), 7.0);
        assert_eq!(wcstod_f32(".5x"), 0.5);
    }

    /// `ForScript_StringToFloat` (0x004C09D0): the CRT takes an exponent after `e`, `E`, `d` or `D`; a letter with no digits after
    /// it (a sign alone included) is not part of the number.
    #[test]
    fn string_to_float_0x004c09d0_takes_e_and_d_exponents() {
        assert_eq!(wcstod_f32("1e2"), 100.0);
        assert_eq!(wcstod_f32("1E2"), 100.0);
        assert_eq!(wcstod_f32("1d2"), 100.0);
        assert_eq!(wcstod_f32("25D-1"), 2.5);
        assert_eq!(wcstod_f32("3e+"), 3.0);
        assert_eq!(wcstod_f32("3dx"), 3.0);
    }

    /// `ForScript_StringToFloat` (0x004C09D0): text with no digits where a number would start is 0.
    #[test]
    fn string_to_float_0x004c09d0_gives_zero_without_digits() {
        for text in ["", "abc", "-", "+", ".", "-.e1", "e5", "   "] {
            assert_eq!(wcstod_f32(text), 0.0, "{text:?}");
        }
    }

    /// `ForScript_StringToFloat` (0x004C09D0): a sign before the number is kept.
    #[test]
    fn string_to_float_0x004c09d0_keeps_the_sign() {
        assert_eq!(wcstod_f32("-1.5"), -1.5);
        assert_eq!(wcstod_f32("  -2e1z"), -20.0);
        assert_eq!(wcstod_f32("+2"), 2.0);
    }

    /// `ForScript_StringToFloat` (0x004C09D0): the double is narrowed to a float (FSTP float ptr at 0x004C09FF): 2^24 + 1 has
    /// no float of its own and rounds to the even 2^24.
    #[test]
    fn string_to_float_0x004c09d0_narrows_the_double_to_a_float() {
        assert_eq!(wcstod_f32("16777217"), 16_777_216.0);
        assert_eq!(wcstod_f32("0.1"), 0.1_f64 as f32);
    }

    /// `ForScript_StringToFloat` (0x004C09D0): a number past the double's range is the CRT's HUGE_VAL (0x00C163B0, loaded at
    /// 0x008E846A), negated for a text that starts with `-` (FCHS at 0x008E8472); narrowed, it stays infinite.
    #[test]
    fn string_to_float_0x004c09d0_gives_a_signed_infinity_past_the_doubles_range() {
        assert_eq!(wcstod_f32("1e999"), f32::INFINITY);
        assert_eq!(wcstod_f32("-1e999"), f32::NEG_INFINITY);
    }

    /// `StringToFloat(s)` run as a script calls it, the stack it leaves.
    fn string_to_float(cells: Vec<Op>) -> Vec<Value> {
        let mut ops = cells;
        ops.push(Op::Action {
            command: STRING_TO_FLOAT,
            args: 1,
        });
        ops.push(Op::Retn);
        run(ops)
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): one string popped (StackPopString at 0x0064F80A) and one float pushed
    /// (StackPushFloat at 0x0064F842); the cell below the argument is left as it was.
    #[test]
    fn stringtofloat_0x0064f7c0_pops_a_string_and_pushes_one_float() {
        assert_eq!(
            string_to_float(vec![Op::Const(Value::Int(7)), s("4.5")]),
            [Value::Int(7), Value::Float(4.5)]
        );
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): the float is `ForScript_StringToFloat`'s (0x0064F82B, `wcstod`): the number the
    /// text starts with, the junk after it ignored.
    #[test]
    fn stringtofloat_0x0064f7c0_reads_the_leading_number_and_ignores_junk() {
        assert_eq!(string_to_float(vec![s("2.5 metres")]), [Value::Float(2.5)]);
        assert_eq!(string_to_float(vec![s("12.75.5")]), [Value::Float(12.75)]);
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): blanks before the number are skipped and its sign kept.
    #[test]
    fn stringtofloat_0x0064f7c0_skips_blanks_and_keeps_the_sign() {
        assert_eq!(string_to_float(vec![s("  -3.25")]), [Value::Float(-3.25)]);
        assert_eq!(string_to_float(vec![s("\t+2")]), [Value::Float(2.0)]);
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): a text that starts with no digits pushes 0.0, and still pushes.
    #[test]
    fn stringtofloat_0x0064f7c0_pushes_zero_without_digits() {
        for t in ["", "abc", ".", "-", "e5"] {
            assert_eq!(string_to_float(vec![s(t)]), [Value::Float(0.0)], "{t:?}");
        }
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): the exponent letter is `e`, `E`, `d` or `D`, taken only with digits after it.
    #[test]
    fn stringtofloat_0x0064f7c0_takes_e_and_d_exponents_with_digits() {
        assert_eq!(string_to_float(vec![s("1d2")]), [Value::Float(100.0)]);
        assert_eq!(string_to_float(vec![s("25D-1")]), [Value::Float(2.5)]);
        assert_eq!(string_to_float(vec![s("1E2")]), [Value::Float(100.0)]);
        assert_eq!(string_to_float(vec![s("1e")]), [Value::Float(1.0)]);
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): `wcstod`'s double is rounded once to a float (FSTP float at 0x004C09FF and
    /// 0x0064F830): "0.1" is the double 0.1 narrowed, and 2^24 + 1 rounds to 2^24.
    #[test]
    fn stringtofloat_0x0064f7c0_pushes_the_double_rounded_to_a_float() {
        assert_eq!(string_to_float(vec![s("0.1")]), [Value::Float(0.1_f64 as f32)]);
        assert_eq!(string_to_float(vec![s("16777217")]), [Value::Float(16_777_216.0)]);
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): a failed StackPopString (`JNZ` at 0x0064F815 not taken) fails the command
    /// (-639, 0x0064F824) before anything is pushed.
    #[test]
    fn stringtofloat_0x0064f7c0_a_failed_pop_fails_and_pushes_nothing() {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Action {
                command: STRING_TO_FLOAT,
                args: 1,
            },
            Op::Retn,
        ];
        let mut world = World::default();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        assert!(!machine.stack().iter().any(|v| matches!(v, Value::Float(_))));
    }
}
