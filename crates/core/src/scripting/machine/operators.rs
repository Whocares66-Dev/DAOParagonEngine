//! Scalar, vector and structured comparisons and arithmetic.

use std::sync::Arc;

use super::{Machine, Pair};
use crate::math::Vec3;
use crate::scripting::value::Value;

/// What a run that divides by zero ends with: the exe's code -644 (`MOV EAX,0xFFFFFD7C` at 0x00A31BD8), which DIV and
/// MOD of ints and DIV of floats and of a vector by a float all jump to.
const DIVISION_BY_ZERO: &str = "division by zero (-644)";

/// A float divisor as DIV tests it before dividing (0x00A31648 for two numbers, 0x00A3153B for a vector by a float):
/// `FLDZ`, `FUCOM`, `TEST AH,0x44`, `JNP 0x00A31BD6`. A divisor equal to zero, of either sign, ends the run; a NaN
/// compares unordered, does not take that exit, and is divided by.
fn nonzero_divisor(divisor: f32) -> Result<(), String> {
    if divisor == 0.0 {
        return Err(DIVISION_BY_ZERO.into());
    }
    Ok(())
}

/// SHRIGHTII as `RunScriptChunk` (0x00A301B0) does it: a number at or above 0 is shifted (`SAR EAX, CL` at 0x00A312D1);
/// one below 0 is negated, shifted and negated again (`NEG`, `SAR`, `NEG` at 0x00A312BB..0x00A312C1), so it rounds
/// toward zero where a plain arithmetic shift rounds down. The count is the low five bits of the operand, as the
/// processor takes `CL`; the least int negates to itself, so its answer is the shifted value's negation.
pub(super) fn shift_right(a: i32, by: i32) -> i32 {
    if a < 0 {
        a.wrapping_neg().wrapping_shr(by as u32).wrapping_neg()
    } else {
        a.wrapping_shr(by as u32)
    }
}

impl Machine {
    pub(super) fn ints(&mut self, f: impl FnOnce(i32, i32) -> i32) -> Result<(), String> {
        self.binary_int(|a, b| Ok(f(a, b)))
    }

    fn binary_int(&mut self, f: impl FnOnce(i32, i32) -> Result<i32, &'static str>) -> Result<(), String> {
        if let [.., Value::Int(a), Value::Int(b)] = self.stack.as_mut_slice() {
            match f(*a, *b) {
                Ok(result) => {
                    *a = result;
                    self.stack.pop();
                    return Ok(());
                }
                Err(error) => {
                    self.stack.truncate(self.stack.len() - 2);
                    return Err(error.into());
                }
            }
        }
        let b = self.pop_int()?;
        let a = self.pop_int()?;
        self.stack.push(Value::Int(f(a, b)?));
        Ok(())
    }

    pub(super) fn remainder(&mut self) -> Result<(), String> {
        // MOD's divisor is tested before the IDIV (`TEST ECX,ECX; JZ 0x00A31BD8` at 0x00A316BA).
        self.binary_int(|a, b| {
            if b == 0 {
                return Err(DIVISION_BY_ZERO);
            }
            Ok(a.wrapping_rem(b))
        })
    }

    /// Pops two operands and pushes whether they are equal (or unequal when `invert`), as EQUAL and NEQUAL compare
    /// them (0x00A30B18 to 0x00A30C1D): cell by cell from the top down, each by its own tag ([`same_cell`]), stopping at
    /// the first pair that differs (`CMP BL,1; JNZ` at 0x00A30B18), so a cell the comparison cannot take ends the run
    /// only when it is reached.
    pub(super) fn push_same(&mut self, pair: Pair, invert: bool) -> Result<(), String> {
        let cells = match pair {
            Pair::Structs(bytes) => usize::from(bytes / 4),
            Pair::VectorVector => 3,
            _ => 1,
        };
        let start = self
            .stack
            .len()
            .checked_sub(cells * 2)
            .ok_or("a comparison past the stack")?;
        if cells == 0 {
            self.stack.push(Value::Int(i32::from(!invert)));
            return Ok(());
        }
        let same = if cells == 1 {
            same_cell(&self.stack[start], &self.stack[start + 1])?
        } else {
            let (a, b) = self.stack[start..].split_at(cells);
            let mut same = true;
            for (a, b) in a.iter().zip(b).rev() {
                if !same_cell(a, b)? {
                    same = false;
                    break;
                }
            }
            same
        };
        self.stack[start] = Value::Int(i32::from(same ^ invert));
        self.stack.truncate(start + 1);
        Ok(())
    }

    /// Pops two numbers and pushes how they order by `f`. Two floats with a NaN among them are unordered, and every
    /// ordering then pushes 0: GEQ, GT, LT and LEQ (0x0D to 0x10) test the x87 flags of `FCOMPP` (0x00A311A6,
    /// 0x00A311E6, 0x00A31203, 0x00A311BF) so that the unordered case, C0, C2 and C3 all set, takes the push of 0
    /// (0x00A30EDC's `JNP`, 0x00A3120A's `JNE`, 0x00A311C6's `JE` not taken), and the run goes on.
    pub(super) fn compare(&mut self, pair: Pair, f: impl Fn(std::cmp::Ordering) -> bool) -> Result<(), String> {
        match pair {
            Pair::IntInt => return self.ints(|a, b| i32::from(f(a.cmp(&b)))),
            Pair::FloatFloat => {}
            other => return Err(format!("an order of {other:?}")),
        }
        if let [.., Value::Float(a), Value::Float(b)] = self.stack.as_slice() {
            let answer = i32::from(a.partial_cmp(b).is_some_and(f));
            let len = self.stack.len();
            self.stack[len - 2] = Value::Int(answer);
            self.stack.pop();
            return Ok(());
        }
        let b = self.pop_float()?;
        let a = self.pop_float()?;
        self.stack.push(Value::Int(i32::from(a.partial_cmp(&b).is_some_and(f))));
        Ok(())
    }

    pub(super) fn arithmetic(&mut self, pair: Pair, op: Arith) -> Result<(), String> {
        match pair {
            Pair::IntInt => return self.binary_int(|a, b| op.ints(a, b)),
            // `RunScriptChunk` (`0x00A30DE5..0x00A30E57` for ADD; `0x00A3157C..0x00A315EE` for SUB/MUL/DIV):
            // 0x21 pops two floats, 0x25 pops a float then an int (`FILD`), 0x26 pops an int (`FILD`) then a float.
            Pair::FloatFloat | Pair::IntFloat | Pair::FloatInt => {
                let (a, b) = match pair {
                    Pair::FloatFloat => {
                        let b = self.pop_float()?;
                        let a = self.pop_float()?;
                        (a, b)
                    }
                    Pair::IntFloat => {
                        let b = self.pop_float()?;
                        let a = self.pop_int()? as f32;
                        (a, b)
                    }
                    Pair::FloatInt => {
                        let b = self.pop_int()? as f32;
                        let a = self.pop_float()?;
                        (a, b)
                    }
                    _ => unreachable!(),
                };
                if op == Arith::Div {
                    nonzero_divisor(b)?; // 0x00A3164E, an int divisor already made a float (FILD at 0x00A31598)
                }
                self.stack.push(Value::Float(op.floats(a, b)));
            }
            Pair::StringString if op == Arith::Add => {
                let b = self.pop_string()?;
                let a = self.pop_string()?;
                let joined = if a.is_empty() {
                    b
                } else if b.is_empty() {
                    a
                } else {
                    let mut out = String::with_capacity(a.len() + b.len());
                    out.push_str(&a);
                    out.push_str(&b);
                    Arc::from(out)
                };
                self.stack.push(Value::String(joined));
            }
            Pair::VectorVector if matches!(op, Arith::Add | Arith::Sub) => {
                let b = self.pop_vector()?;
                let a = self.pop_vector()?;
                self.push_vector(Vec3::new(op.floats(a.x, b.x), op.floats(a.y, b.y), op.floats(a.z, b.z)));
            }
            Pair::VectorFloat if matches!(op, Arith::Mul | Arith::Div) => {
                let b = self.pop_float()?;
                let a = self.pop_vector()?;
                if op == Arith::Div {
                    nonzero_divisor(b)?; // 0x00A31541
                }
                self.push_vector(Vec3::new(op.floats(a.x, b), op.floats(a.y, b), op.floats(a.z, b)));
            }
            Pair::FloatVector if op == Arith::Mul => {
                let b = self.pop_vector()?;
                let a = self.pop_float()?;
                self.push_vector(Vec3::new(a * b.x, a * b.y, a * b.z));
            }
            // DIV of a float and a vector takes the same path as a vector and a float (0x00A31488: the two pairs differ
            // only in which is popped first): the float is the divisor, tested against zero at 0x00A31541, and the
            // result is the vector divided by it (`Vector3::DivideScalar` 0x004D47E0).
            Pair::FloatVector if op == Arith::Div => {
                let a = self.pop_vector()?;
                let b = self.pop_float()?;
                nonzero_divisor(b)?;
                self.push_vector(Vec3::new(a.x / b, a.y / b, a.z / b));
            }
            other => return Err(format!("{op:?} of {other:?}")),
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arith {
    Add,
    Sub,
    Mul,
    Div,
}

impl Arith {
    fn ints(self, a: i32, b: i32) -> Result<i32, &'static str> {
        Ok(match self {
            Self::Add => a.wrapping_add(b),
            Self::Sub => a.wrapping_sub(b),
            Self::Mul => a.wrapping_mul(b),
            // `TEST ECX,ECX; JZ 0x00A31BD8` at 0x00A313A2, before the IDIV.
            Self::Div if b == 0 => return Err(DIVISION_BY_ZERO),
            Self::Div => a.wrapping_div(b),
        })
    }

    fn floats(self, a: f32, b: f32) -> f32 {
        match self {
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => a / b,
        }
    }
}

/// Whether two cells are equal to EQUAL and NEQUAL. A string or a resource cell (tags 5 and 0x60, tested at 0x00A30B93
/// and 0x00A30B98) is compared by `ECBase::ECString::EqualsNoCase` 0x004C0A50 (the CALL at 0x00A30BFE): the same
/// length, then `WideEqualNoCase` 0x004C0350, which folds A to Z and no other letter. The compiler types a resource as
/// a string, so one side may be a resource and the other a string (gen00tr_talk's `rDialogOverride != NONE`): the texts
/// are compared whichever each is. An engine structure (tags 0x10 to 0x19) is compared by the implementer's slot +0x1C
/// (0x00A30BC0 to 0x00A30BE4: `CompareGameDefinedStructure` 0x00652CF0,
/// [`crate::scripting::value::Engine::script_equals`]): by its contents as its type has them, a null one equal to none.
/// An int, a float and an object are compared by value. A cell of any other tag, an array's among them, has no case:
/// the tag less 0x10 is above 9 and the run ends with -648 (`JA 0x00A31BCF` at 0x00A30BAA), so no two arrays are ever
/// compared by a script.
fn same_cell(a: &Value, b: &Value) -> Result<bool, String> {
    Ok(match (a, b) {
        (Value::String(a) | Value::Resource(a), Value::String(b) | Value::Resource(b)) => a.eq_ignore_ascii_case(b),
        (_, Value::Array(tag, _)) => return Err(format!("a comparison of a cell tagged {tag:#x} (-648)")),
        (Value::Engine(a), Value::Engine(b)) => a.script_equals(b),
        _ => a == b,
    })
}
