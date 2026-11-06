//! Script functions of maths, vectors and strings (dev/plan.md, workstream 3): pure functions
//! of their arguments, by their script.ldf numbers. Angles are in degrees (NWN's; Dragon Age's
//! not read).

use std::sync::Arc;

use crate::vm::functions::Functions;
use crate::vm::machine::Machine;
use crate::vm::value::Value;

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

/// `SubString` (0x006503F0): `min(count, len - start)` units from `start`, both unsigned; nothing where `start` is past the
/// end, the rest of the string where `count` is negative or too long.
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
/// (MSVC's `find`; strings.md marks it inferred).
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

/// The sign, value and overflow of a number as the CRT's integer parsers read it with base 0: `0x` or `0X` hex, else a
/// leading `0` octal, else decimal, as far as digits go.
fn crt_integer(s: &str) -> (bool, u64, bool) {
    let s = s.trim_start_matches(is_space);
    let (negative, s) = match s.chars().next() {
        Some('-') => (true, &s[1..]),
        Some('+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (radix, digits) = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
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
    let (negative, value, overflow) = crt_integer(s);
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
#[allow(dead_code)] // no caller is ported yet: the exe's callers of WideToLong are in other batches
pub(crate) fn wcstoul(s: &str) -> u32 {
    let (negative, value, overflow) = crt_integer(s);
    if overflow || value > u64::from(u32::MAX) {
        u32::MAX
    } else if negative {
        (value as u32).wrapping_neg()
    } else {
        value as u32
    }
}

/// `ForScript_StringToFloat` (0x004C09D0): the CRT's `wcstod` (0x008E84B5) of the string, narrowed to a float. Blanks, a
/// sign, digits with a point and an `e` exponent are read as far as they go; no digits gives 0, trailing junk is ignored,
/// the C locale's point. INFERRED: that this MSVC 8 CRT reads no `inf` or `nan` and takes no `d` exponent (its age; the
/// routine was not read past its call).
pub(crate) fn wcstod_f32(s: &str) -> f32 {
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
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    s[..end].parse::<f64>().map_or(0.0, |d| d as f32)
}

/// The type byte of a string array.
const STRINGS: u8 = 0x42;

/// A vector from "x y z" (spaces between, as many as there are); none unless it is three floats.
fn string_vector(s: &str) -> Option<[f32; 3]> {
    let mut parts = s.split_whitespace().map(|p| p.parse::<f32>().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

impl Functions<'_> {
    pub(crate) fn string_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            26 => {
                let i = m.pop_int()?;
                m.push(Value::Int(i.wrapping_abs()));
            }
            27..=34 | 36 | 61 | 62 => {
                let f = m.pop_float()?;
                m.push(Value::Float(match command {
                    27 => f.abs(),
                    28 => f.cos(),
                    29 => f.sin(),
                    30 => f.tan(),
                    31 => f.acos(),
                    32 => f.asin(),
                    33 => f.atan(),
                    34 => f.ln(),
                    36 => f.sqrt(),
                    61 => f * 0.3048,
                    _ => f * 0.9144,
                }));
            }
            35 => {
                let f = m.pop_float()?;
                let e = m.pop_float()?;
                m.push(Value::Float(f.powf(e)));
            }
            38 => {
                let a = self.pop_location(m)?;
                let b = self.pop_location(m)?;
                let d = (0..3)
                    .map(|i| (a.position[i] - b.position[i]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                m.push(Value::Float(if a.area == b.area { d } else { -1.0 }));
            }
            40 => {
                let v = m.pop_vector()?;
                m.push(Value::Int((v == [0.0; 3]).into()));
            }
            42 => {
                let v = m.pop_vector()?;
                m.push(Value::Float(v.iter().map(|c| c * c).sum::<f32>().sqrt()));
            }
            43 => {
                let v = m.pop_vector()?;
                let l = v.iter().map(|c| c * c).sum::<f32>().sqrt();
                m.push_vector(if l > 0.0 { v.map(|c| c / l) } else { v });
            }
            44 => {
                let a = m.pop_float()?.to_radians();
                m.push_vector([a.cos(), a.sin(), 0.0]);
            }
            45 => {
                let v = m.pop_vector()?;
                m.push(Value::Float(v[1].atan2(v[0]).to_degrees().rem_euclid(360.0)));
            }
            53 => {
                let s = m.pop_string()?;
                m.push(Value::Float(wcstod_f32(&s)));
            }
            54 => {
                let o = m.pop_object()?;
                m.push(text(format!("{o:x}")));
            }
            55 => {
                let v = m.pop_vector()?;
                m.push(text(format!("{:.3} {:.3} {:.3}", v[0], v[1], v[2])));
            }
            56 => {
                // StringToVector: "x y z", as VectorToString writes it; an empty vector where the
                // string is not three floats.
                let s = m.pop_string()?;
                m.push_vector(string_vector(&s).unwrap_or([0.0; 3]));
            }
            383 => {
                // ECSplitString: split at every comma, script.ldf's hard-coded delimiter; the
                // pieces as they are (empty ones kept), none for the empty string.
                let s = m.pop_string()?;
                let pieces = if s.is_empty() {
                    Vec::new()
                } else {
                    s.split(',').map(text).collect()
                };
                m.push(Value::Array(STRINGS, pieces));
            }
            57 => {
                let i = m.pop_int()?;
                m.push(text(format!("0x{:08x}", i as u32)));
            }
            58 => {
                // HexStringToInt shares StringToInt's handler (0x0064F510): wcstol with base 0, so a string
                // without "0x" is read as decimal.
                let s = m.pop_string()?;
                m.push(Value::Int(wcstol(&s)));
            }
            59 => {
                let s = m.pop_string()?;
                m.push(Value::Int(s.chars().next().map_or(0, |c| c as i32)));
            }
            60 => {
                let i = m.pop_int()?;
                m.push(text(char::from_u32(i as u32).map(String::from).unwrap_or_default()));
            }
            97 | 98 => {
                // ForScript_StringUpperCase (0x004C38E0) and LowerCase (0x004C3A50): the ASCII letters only, unit by
                // unit; no locale (strings.md).
                let s = m.pop_string()?;
                m.push(text(if command == 97 {
                    s.to_ascii_uppercase()
                } else {
                    s.to_ascii_lowercase()
                }));
            }
            99 | 100 => {
                let s = m.pop_string()?;
                let n = m.pop_int()?;
                m.push(text(if command == 100 {
                    string_left(&s, n)
                } else {
                    string_right(&s, n)
                }));
            }
            101 => {
                let dest = m.pop_string()?;
                let s = m.pop_string()?;
                let at = m.pop_int()?;
                m.push(text(insert_string(&dest, &s, at)));
            }
            102 => {
                let s = m.pop_string()?;
                let start = m.pop_int()?;
                let count = m.pop_int()?;
                m.push(text(sub_string(&s, start, count)));
            }
            103 => {
                let s = m.pop_string()?;
                let sub = m.pop_string()?;
                let start = m.pop_int()?;
                m.push(Value::Int(find_sub_string(&s, &sub, start)));
            }
            732 => {
                let r = m.pop_string()?;
                m.push(text(r));
            }
            733 => {
                let r = m.pop_string()?;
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
        26..=34 | 36 | 61 | 62 => 1,
        35 | 38 => 2,
        40 | 42 | 43 | 44 | 45 | 53 | 54 | 55 | 56 | 57 | 58 | 59 | 60 | 97 | 98 | 732 | 383 => 1,
        99 | 100 | 733 => 2,
        101..=103 => 3,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::machine::{Op, Script};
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

    #[test]
    fn a_vector_through_a_string_and_back() {
        assert_eq!(string_vector("1.500 -2.000 3.250"), Some([1.5, -2.0, 3.25]));
        assert_eq!(string_vector("  1 2   3 "), Some([1.0, 2.0, 3.0]));
        assert_eq!(string_vector("1 2"), None);
        assert_eq!(string_vector("1 2 3 4"), None);
        assert_eq!(string_vector("1 x 3"), None);
        // VectorToString(StringToVector("1 2.5 -3")), and StringToVector of nonsense.
        let stack = run(vec![
            s("1 2.5 -3"),
            Op::Action { command: 56, args: 1 },
            Op::Action { command: 55, args: 1 },
            s("nonsense"),
            Op::Action { command: 56, args: 1 },
            Op::Retn,
        ]);
        assert_eq!(
            stack,
            [
                text("1.000 2.500 -3.000"),
                Value::Float(0.0),
                Value::Float(0.0),
                Value::Float(0.0)
            ]
        );
    }

    #[test]
    fn a_string_split_at_its_commas() {
        let stack = run(vec![
            s("a,b,,c"),
            Op::Action { command: 383, args: 1 },
            s(""),
            Op::Action { command: 383, args: 1 },
            Op::Retn,
        ]);
        assert_eq!(
            stack,
            [
                Value::Array(STRINGS, vec![text("a"), text("b"), text(""), text("c")]),
                Value::Array(STRINGS, Vec::new()),
            ]
        );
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
        assert_eq!(sub_string("abcd", 5, 1), "");
        assert_eq!(sub_string("abcd", -1, 1), "");
        assert_eq!(insert_string("ad", "bc", 1), "abcd");
        assert_eq!(insert_string("ad", "bc", 2), "adbc");
        assert_eq!(insert_string("ad", "bc", 3), "ad");
        assert_eq!(insert_string("ad", "bc", -1), "ad");
        assert_eq!(find_sub_string("abcabc", "bc", 2), 4);
        assert_eq!(find_sub_string("abc", "bc", -1), -1);
        assert_eq!(find_sub_string("abc", "x", 0), -1);
        // A character outside the Basic Multilingual Plane is two units.
        assert_eq!(string_left("\u{1F600}a", 2), "\u{1F600}");
    }

    #[test]
    fn case_changes_only_ascii_letters() {
        // 0x004C38E0: 'a' to 'z' only, whatever the locale.
        let stack = run(vec![
            s("abc\u{e9}z"),
            Op::Action { command: 97, args: 1 },
            s("ABC\u{c9}Z"),
            Op::Action { command: 98, args: 1 },
            Op::Retn,
        ]);
        assert_eq!(stack, [text("ABC\u{e9}Z"), text("abc\u{c9}z")]);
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
        let stack = run(vec![s("10"), Op::Action { command: 58, args: 1 }, Op::Retn]);
        assert_eq!(stack, [Value::Int(10)]);
        // wcstod narrowed to a float (0x004C09D0).
        assert_eq!(wcstod_f32(" 1.5e2xyz"), 150.0);
        assert_eq!(wcstod_f32("-.5"), -0.5);
        assert_eq!(wcstod_f32("e5"), 0.0);
        assert_eq!(wcstod_f32("2e"), 2.0);
    }
}
