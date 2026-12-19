//! Stack cells, typed pops and the instructions that copy or address cells.

use std::sync::Arc;

use super::Machine;
use crate::math::Vec3;
use crate::scripting::value::{Kind, OBJECT_INVALID, Value};

impl Machine {
    /// The stack as it stands (what a script left: a conditional's answer).
    pub fn stack(&self) -> &[Value] {
        &self.stack
    }

    /// Whether the run left the stack as `CVirtualMachine::RunScript` (0x00A31E70) accepts: where it began or with one
    /// cell more, a returned value (0x00A3201B the count one past the saved, 0x00A32061 the count as saved). Any other
    /// count makes RunScript answer 0 (0x00A32075), the script not run as far as its caller can tell. A run's stack
    /// starts empty here, so no more than one cell.
    pub fn left_balanced(&self) -> bool {
        self.stack.len() <= 1
    }

    /// Whether the run has a valid `OBJECT_SELF`: the flag `RunScript` (0x00A31E70) is given with the object and keeps
    /// for the run (VM +0x16E8, handed to the command implementer at +4), which four commands test (GetPCSpeaker
    /// 0x00661870, GetItemPossessedBy 0x0065CBA0, CommandStartConversation 0x0066E1F0, CreateItemOnObject 0x00673630).
    /// Defaults to `self.caller != OBJECT_INVALID` unless overridden via [`Self::set_self_valid`].
    pub fn self_valid(&self) -> bool {
        self.self_valid.unwrap_or(self.caller != OBJECT_INVALID)
    }

    /// Sets `CVirtualMachine`'s explicit `selfValid` flag (VM +0x16E8) independently of `caller`.
    pub fn set_self_valid(&mut self, valid: bool) {
        self.self_valid = Some(valid);
    }

    /// The int a run left, as `CVirtualMachine::GetReturnInteger` (0x00A2D1B0) answers it: the value `RunLoadedScript`
    /// (0x00A31D00) keeps at +0x58/+0x5C when a single cell of type 3 is what the script left (DAOLib dev/NCS.md, "What
    /// RunScript returns"); none for any other leaving, so a caller does not read a stray cell as an answer.
    pub fn return_integer(&self) -> Option<i32> {
        match self.stack.as_slice() {
            [Value::Int(i)] => Some(*i),
            _ => None,
        }
    }

    /// Pushes a cell: `StackPushInteger` 0x00A2D650, `Float` 0x00A2D690, `String` 0x00A2D730 (the exe copies the string
    /// into a cell of its own, as a `Value` owns its), `Resource` 0x00A2D890, `Object` 0x00A2D980, `NewArray`
    /// 0x00A2F140 (an empty array of its own, [`Value::array`]) and `Vector` 0x00A2D6D0 ([`Machine::push_vector`], x
    /// first). The exe's push cannot fail but by memory; the stack grows without a limit here as there.
    pub fn push(&mut self, value: Value) {
        self.stack.push(value);
    }

    /// Pops the top cell, whatever it is (`StackPopValue` 0x00A2F720, which hands the cell's type and value on); an
    /// empty stack is an error (the exe answers 0 for `count < 1`, and the command then returns -639).
    pub fn pop(&mut self) -> Result<Value, String> {
        self.stack.pop().ok_or_else(|| "the stack is empty".to_owned())
    }

    /// `StackPopInteger` (0x00A2F3C0): the top cell must be an int (type 3), or the pop fails and the script with it
    /// (-639), the cell left where it is: the type is tested before `CVirtualMachineStack::Truncate` takes the cell.
    /// `pop_float` is `StackPopFloat` 0x00A2F410 (type 4), `pop_string` `StackPopString` 0x00A2F4C0 and
    /// `StackPopResource` 0x00A2F5F0, `pop_object` `StackPopObject` 0x00A2F6D0 (type 6), each of the same shape, and
    /// `pop_vector` `StackPopVector` 0x00A2F460, three float pops (z, y, x in turn) that stop at the first to fail, the
    /// floats above it taken. The exe's pop of a string asks its cell's tag to be 5 and a resource's 0x60, each
    /// refusing the other's (`pop_string`, `stack_pop_resource`).
    pub fn pop_int(&mut self) -> Result<i32, String> {
        self.pop_typed("an int", Value::int)
    }

    pub fn pop_float(&mut self) -> Result<f32, String> {
        self.pop_typed("a float", Value::float)
    }

    /// `StackPopString` (0x00A2F4C0): the top cell's tag must be 5, a string (`CMP [cell type],5` at 0x00A2F4E7); any
    /// other, a resource's 0x60 included, fails the pop and the script with it (-639), the stack untouched.
    pub fn pop_string(&mut self) -> Result<Arc<str>, String> {
        self.pop_text(Kind::String, "a string")
    }

    /// `StackPopResource` (0x00A2F5F0): the top cell's tag must be 0x60, a resource (`CMP [cell type],0x60` and the
    /// `JNZ` at 0x00A2F61B); a string's 5 fails the pop and the script with it (-639), the stack untouched.
    pub fn stack_pop_resource(&mut self) -> Result<Arc<str>, String> {
        self.pop_text(Kind::Resource, "a resource")
    }

    fn pop_text(&mut self, kind: Kind, wanted: &str) -> Result<Arc<str>, String> {
        let top = self.stack.last().ok_or("the stack is empty")?;
        if !matches!(
            (kind, top),
            (Kind::String, Value::String(_)) | (Kind::Resource, Value::Resource(_))
        ) {
            return Err(format!("{wanted} wanted, {top:?} found"));
        }
        match self.stack.pop() {
            Some(Value::String(text) | Value::Resource(text)) => Ok(text),
            _ => unreachable!(),
        }
    }

    pub fn pop_object(&mut self) -> Result<u32, String> {
        self.pop_typed("an object", Value::object)
    }

    /// The typed pops' shape: the top cell read by `take`, and popped only where `take` answers.
    fn pop_typed<T>(&mut self, wanted: &str, take: impl FnOnce(&Value) -> Option<T>) -> Result<T, String> {
        let top = self.stack.last().ok_or("the stack is empty")?;
        let taken = take(top).ok_or_else(|| format!("{wanted} wanted, {top:?} found"))?;
        self.stack.pop();
        Ok(taken)
    }

    /// A vector, its x pushed first and z on top.
    pub fn pop_vector(&mut self) -> Result<Vec3, String> {
        if let [rest @ .., Value::Float(x), Value::Float(y), Value::Float(z)] = self.stack.as_slice() {
            let vector = Vec3::new(*x, *y, *z);
            let remaining = rest.len();
            self.stack.truncate(remaining);
            return Ok(vector);
        }
        // Preserve the partial pops when one of the three cells has the wrong type.
        let z = self.pop_float()?;
        let y = self.pop_float()?;
        let x = self.pop_float()?;
        Ok(Vec3::new(x, y, z))
    }

    pub fn push_vector(&mut self, Vec3 { x, y, z }: Vec3) {
        self.stack.extend([Value::Float(x), Value::Float(y), Value::Float(z)]);
    }

    /// The cell `offset` bytes from the top (negative, as the instructions give it).
    pub(super) fn cell_from_top(&self, offset: i32) -> Result<usize, String> {
        let cells = offset / 4;
        let at = self.stack.len() as i64 + i64::from(cells);
        usize::try_from(at)
            .ok()
            .filter(|a| *a < self.stack.len())
            .ok_or_else(|| format!("stack offset {offset} is outside the stack"))
    }

    /// The cell `offset` bytes from the base pointer.
    pub(super) fn cell_from_bp(&self, offset: i32) -> Result<usize, String> {
        let at = self.bp as i64 + i64::from(offset / 4);
        usize::try_from(at)
            .ok()
            .filter(|a| *a < self.stack.len())
            .ok_or_else(|| format!("base pointer offset {offset} is outside the stack"))
    }

    /// One instruction: the next to run, or None when the outermost call has returned.
    /// Mutates the top `Value::Int` cell in place without popping and re-pushing.
    pub(super) fn mutate_top_int(&mut self, f: impl FnOnce(i32) -> i32) -> Result<(), String> {
        match self.stack.last_mut() {
            Some(Value::Int(a)) => {
                *a = f(*a);
                Ok(())
            }
            Some(top) => Err(format!("an int wanted, {top:?} found")),
            None => Err("the stack is empty".to_owned()),
        }
    }

    /// CPDOWNSP and CPDOWNBP (`op` in the error): the top `size` bytes copied over the cells from `to` on.
    pub(super) fn copy_down(&mut self, to: usize, size: u16, op: &str) -> Result<(), String> {
        let cells = usize::from(size / 4);
        let from = self
            .stack
            .len()
            .checked_sub(cells)
            .ok_or_else(|| format!("{op} past the stack"))?;
        let end = to + cells;
        if end > self.stack.len() {
            return Err(format!("{op} past the stack"));
        }
        if to == from || cells == 0 {
            return Ok(());
        }
        if cells == 1 {
            self.stack[to] = self.stack[from].clone();
        } else if end <= from {
            let (dst, src) = self.stack.split_at_mut(from);
            dst[to..end].clone_from_slice(src);
        } else {
            for i in 0..cells {
                self.stack[to + i] = self.stack[from + i].clone();
            }
        }
        Ok(())
    }

    /// CPTOPSP and CPTOPBP (`op` in the error): a copy of the `size` bytes from the cell `from` on pushed.
    pub(super) fn copy_top(&mut self, from: usize, size: u16, op: &str) -> Result<(), String> {
        let cells = usize::from(size / 4);
        if cells == 1 {
            let cell = self.stack.get(from).ok_or_else(|| format!("{op} past the stack"))?;
            self.stack.push(cell.clone());
            return Ok(());
        }
        let end = from + cells;
        if end > self.stack.len() {
            return Err(format!("{op} past the stack"));
        }
        self.stack.extend_from_within(from..end);
        Ok(())
    }

    /// `CVirtualMachineStack::AddToInteger` (0x00A2D110), which INC and DEC call: the cell is stepped only where its
    /// tag is the integer's (`CMP [EDX+EAX*4], 3; JNZ` at 0x00A2D121); a cell of another type is left as it is and the
    /// run goes on, the opcode's case moving past the instruction whatever was answered.
    pub(super) fn add_to(&mut self, at: usize, by: i32) {
        if let Value::Int(i) = &mut self.stack[at] {
            *i = i.wrapping_add(by);
        }
    }
}
