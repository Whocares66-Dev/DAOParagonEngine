//! The engine's script functions (dev/plan.md, workstream 3), by their numbers in script.ldf. The
//! compiler pushes every parameter, the defaults too, so a command's argument count is its
//! declaration's; a call with another count is an error, not a guess.
//!
//! Here so far: printing, conversions, strings, local variables, objects by tag and their
//! fields, `Random`. Each family is added as the scripts in reach call it.

use std::sync::Arc;

use crate::machine::{Host, Machine};
use crate::value::{OBJECT_INVALID, Value};
use crate::world::World;

/// The script functions over a world, for one script run on behalf of `caller` (`OBJECT_SELF`).
#[derive(Debug)]
pub struct Functions<'a> {
    pub world: &'a mut World,
    /// What the printing functions wrote, in order.
    pub log: Vec<String>,
    /// `Random`'s state: xorshift, seeded by the host.
    pub seed: u64,
}

impl<'a> Functions<'a> {
    pub fn new(world: &'a mut World) -> Self {
        Self {
            world,
            log: Vec::new(),
            seed: 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn random(&mut self, below: i32) -> i32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        if below <= 0 {
            0
        } else {
            (self.seed % below as u64) as i32
        }
    }
}

/// The arguments a command takes, by its declaration in script.ldf: None for one not here.
fn arity(command: u16) -> Option<u8> {
    Some(match command {
        0 | 2 => 2,             // PrintInteger, PrintString (the value, bPrepend)
        1 => 4,                 // PrintFloat (fFloat, nWidth, nDecimals, bPrepend)
        5 => 1,                 // PrintToLog
        25 => 1,                // Random
        48..=51 => 1,           // IntToFloat, FloatToInt, IntToString, StringToInt
        52 => 3,                // FloatToString (fFloat, nWidth, nDecimals)
        63 | 66 | 69 | 72 => 2, // GetLocalInt, GetLocalFloat, GetLocalString, GetLocalObject
        64 | 67 | 70 | 73 => 3, // SetLocalInt, SetLocalFloat, SetLocalString, SetLocalObject
        82 => 2,                // PrintToLogWindow
        96 => 1,                // GetStringLength
        141 => 1,               // GetObjectActive
        206..=209 => 1,         // IsObjectValid, GetObjectType, GetResRef, GetTag
        211 => 2,               // GetObjectByTag
        223 => 1,               // GetArea
        224 => 0,               // GetModule
        _ => return None,
    })
}

impl Host for Functions<'_> {
    fn call(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let wanted = arity(command).ok_or_else(|| format!("script function {command} is not here yet"))?;
        if args != wanted {
            return Err(format!(
                "script function {command} takes {wanted} arguments, given {args}"
            ));
        }
        match command {
            0 => {
                let n = m.pop_int()?;
                m.pop_int()?;
                self.log.push(n.to_string());
            }
            1 => {
                let f = m.pop_float()?;
                let width = m.pop_int()?;
                let decimals = m.pop_int()?;
                m.pop_int()?;
                self.log.push(float_text(f, width, decimals));
            }
            2 => {
                let s = m.pop_string()?;
                m.pop_int()?;
                self.log.push(s.to_string());
            }
            5 => {
                let s = m.pop_string()?;
                self.log.push(s.to_string());
            }
            25 => {
                let below = m.pop_int()?;
                let n = self.random(below);
                m.push(Value::Int(n));
            }
            48 => {
                let i = m.pop_int()?;
                m.push(Value::Float(i as f32));
            }
            49 => {
                let f = m.pop_float()?;
                m.push(Value::Int(f as i32));
            }
            50 => {
                let i = m.pop_int()?;
                m.push(text(i.to_string()));
            }
            51 => {
                let s = m.pop_string()?;
                m.push(Value::Int(leading_int(&s)));
            }
            52 => {
                let f = m.pop_float()?;
                let width = m.pop_int()?;
                let decimals = m.pop_int()?;
                m.push(text(float_text(f, width, decimals)));
            }
            63 | 66 | 69 | 72 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                let locals = self.world.get(object).map(|o| &o.locals);
                m.push(match command {
                    63 => Value::Int(locals.and_then(|l| l.ints.get(&*name)).copied().unwrap_or(0)),
                    66 => Value::Float(locals.and_then(|l| l.floats.get(&*name)).copied().unwrap_or(0.0)),
                    69 => text(locals.and_then(|l| l.strings.get(&*name)).cloned().unwrap_or_default()),
                    _ => Value::Object(
                        locals
                            .and_then(|l| l.objects.get(&*name))
                            .copied()
                            .unwrap_or(OBJECT_INVALID),
                    ),
                });
            }
            64 | 67 | 70 | 73 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let value = m.pop()?;
                if let Some(o) = self.world.get_mut(object) {
                    let l = &mut o.locals;
                    match (command, value) {
                        (64, Value::Int(v)) => _ = l.ints.insert(name, v),
                        (67, Value::Float(v)) => _ = l.floats.insert(name, v),
                        (70, Value::String(v)) => _ = l.strings.insert(name, v.to_string()),
                        (73, Value::Object(v)) => _ = l.objects.insert(name, v),
                        (_, v) => return Err(format!("SetLocal ({command}) given {v:?}")),
                    }
                }
            }
            82 => {
                let s = m.pop_string()?;
                m.pop_string()?;
                self.log.push(s.to_string());
            }
            96 => {
                let s = m.pop_string()?;
                m.push(Value::Int(s.chars().count() as i32));
            }
            141 => {
                let object = m.pop_object()?;
                m.push(Value::Int(self.world.get(object).is_some_and(|o| o.active).into()));
            }
            206 => {
                let object = m.pop_object()?;
                m.push(Value::Int(self.world.get(object).is_some().into()));
            }
            207 => {
                let object = m.pop_object()?;
                m.push(Value::Int(self.world.get(object).map_or(0, |o| o.kind.bit())));
            }
            208 | 209 => {
                let object = m.pop_object()?;
                let o = self.world.get(object);
                m.push(text(
                    o.map(|o| {
                        if command == 208 {
                            o.resref.clone()
                        } else {
                            o.tag.clone()
                        }
                    })
                    .unwrap_or_default(),
                ));
            }
            211 => {
                let tag = m.pop_string()?;
                let nth = m.pop_int()?;
                let found = usize::try_from(nth).ok().and_then(|n| self.world.by_tag(&tag, n));
                m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
            }
            223 => {
                let object = m.pop_object()?;
                m.push(Value::Object(self.world.get(object).map_or(OBJECT_INVALID, |o| o.area)));
            }
            224 => m.push(Value::Object(self.world.module())),
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

fn text(s: impl Into<Arc<str>>) -> Value {
    Value::String(s.into())
}

/// A float as `FloatToString` writes it: `nDecimals` places, right-aligned in `nWidth` (NWN's).
fn float_text(f: f32, width: i32, decimals: i32) -> String {
    let decimals = decimals.clamp(0, 9) as usize;
    let width = width.clamp(0, 18) as usize;
    format!("{f:>width$.decimals$}")
}

/// The int a string starts with, as `StringToInt` reads it (C's atoi: 0 for none).
fn leading_int(s: &str) -> i32 {
    let s = s.trim_start();
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let n: i64 = digits.chars().take_while(char::is_ascii_digit).fold(0i64, |n, c| {
        (n * 10 + i64::from(c as u8 - b'0')).min(i64::from(i32::MAX) + 1)
    });
    (sign * n).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Op, Script};
    use crate::world::ObjectType;

    fn s(text: &str) -> Op {
        Op::Const(Value::String(Arc::from(text)))
    }

    #[test]
    fn locals_and_tags() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "bhm100ar", "bhm100ar", world.module(), [0.0; 3]);
        let templar = world.add(
            ObjectType::Creature,
            "bhm100cr_templar",
            "bhm100cr_templar",
            area,
            [1.0, 2.0, 0.0],
        );
        // SetLocalInt(GetObjectByTag("bhm100cr_templar"), "AMBIENT_SYSTEM_STATE", 3); then print
        // it back, and the templar's tag through OBJECT_SELF. Arguments are pushed last first.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(3)),
                s("AMBIENT_SYSTEM_STATE"),
                Op::Const(Value::Int(0)),
                s("BHM100CR_TEMPLAR"),
                Op::Action { command: 211, args: 2 },
                Op::Action { command: 64, args: 3 },
                Op::Const(Value::Int(0)),
                s("AMBIENT_SYSTEM_STATE"),
                Op::Const(Value::Object(0)),
                Op::Action { command: 63, args: 2 },
                Op::Action { command: 50, args: 1 },
                Op::Action { command: 2, args: 2 },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Object(0)),
                Op::Action { command: 209, args: 1 },
                Op::Action { command: 2, args: 2 },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = templar;
        let mut functions = Functions::new(&mut world);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["3", "bhm100cr_templar"]);
        assert_eq!(world.get(templar).unwrap().locals.ints["AMBIENT_SYSTEM_STATE"], 3);
    }

    #[test]
    fn a_wrong_argument_count_is_an_error() {
        let mut world = World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![s("hello"), Op::Action { command: 2, args: 1 }, Op::Retn],
        ));
        let error = Machine::default()
            .run(&script, &mut Functions::new(&mut world))
            .unwrap_err();
        assert!(error.what.contains("takes 2"), "{error}");
    }

    #[test]
    fn conversions() {
        assert_eq!(leading_int("  -42abc"), -42);
        assert_eq!(leading_int("x"), 0);
        assert_eq!(float_text(1.5, 18, 2), "              1.50");
        assert_eq!(float_text(0.25, 0, 3), "0.250");
    }
}
