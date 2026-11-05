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

/// A string's characters from `start`, `count` of them, as SubString takes them (out of range:
/// what is there).
fn chars(s: &str, start: i32, count: i32) -> String {
    s.chars()
        .skip(start.max(0) as usize)
        .take(count.max(0) as usize)
        .collect()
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
                let n: String = s
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
                    .collect();
                m.push(Value::Float(n.parse().unwrap_or(0.0)));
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
                let s = m.pop_string()?;
                let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
                m.push(Value::Int(u32::from_str_radix(t, 16).unwrap_or(0) as i32));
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
                let s = m.pop_string()?;
                m.push(text(if command == 97 {
                    s.to_uppercase()
                } else {
                    s.to_lowercase()
                }));
            }
            99 | 100 => {
                let s = m.pop_string()?;
                let n = m.pop_int()?.max(0) as usize;
                let len = s.chars().count();
                m.push(text(if command == 100 {
                    s.chars().take(n).collect::<String>()
                } else {
                    s.chars().skip(len.saturating_sub(n)).collect()
                }));
            }
            101 => {
                let dest = m.pop_string()?;
                let s = m.pop_string()?;
                let at = (m.pop_int()?.max(0) as usize).min(dest.chars().count());
                let mut out: String = dest.chars().take(at).collect();
                out.push_str(&s);
                out.extend(dest.chars().skip(at));
                m.push(text(out));
            }
            102 => {
                let s = m.pop_string()?;
                let start = m.pop_int()?;
                let count = m.pop_int()?;
                m.push(text(chars(&s, start, count)));
            }
            103 => {
                let s = m.pop_string()?;
                let sub = m.pop_string()?;
                let start = m.pop_int()?.max(0) as usize;
                let tail: String = s.chars().skip(start).collect();
                let found = tail
                    .find(&*sub)
                    .map_or(-1, |b| (start + tail[..b].chars().count()) as i32);
                m.push(Value::Int(found));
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
}
