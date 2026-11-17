//! The instructions and the machine that runs them.

use crate::math::Vec3;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::scripting::value::{Kind, OBJECT_INVALID, Value};

/// The types of a binary instruction's operands, by its type byte (NWN's): 0x20 int and int,
/// 0x21 floats, 0x22 objects, 0x23 strings, 0x24 two structs of a size, 0x25 int and float,
/// 0x26 float and int, 0x30 and up two engine structures, 0x3A vectors, 0x3B vector and float,
/// 0x3C float and vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    IntInt,
    FloatFloat,
    ObjectObject,
    StringString,
    /// Two structs of this many bytes each.
    Structs(u16),
    IntFloat,
    FloatInt,
    /// Two engine structures of a type byte (0x30 and up, less 0x20 for the type).
    Engines(u8),
    VectorVector,
    VectorFloat,
    FloatVector,
}

/// An instruction, decoded. Stack offsets and sizes are in bytes, as the file has them (a cell is
/// four); a jump's is from the jump's own offset.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Copies `size` bytes from the top over the cells `offset` below the top.
    CpDownSp {
        offset: i32,
        size: u16,
    },
    /// Reserves a cell of a type's default value.
    RsAdd(Kind),
    /// Pushes a copy of `size` bytes from `offset` below the top.
    CpTopSp {
        offset: i32,
        size: u16,
    },
    Const(Value),
    /// The script's OBJECT_SELF constant: the run's own object (-1 with none).
    SelfObject,
    /// Calls the engine's command `command` with `args` arguments on the stack.
    Action {
        command: u16,
        args: u8,
    },
    LogAnd,
    LogOr,
    IncOr,
    ExcOr,
    BoolAnd,
    Equal(Pair),
    NotEqual(Pair),
    Geq(Pair),
    Gt(Pair),
    Lt(Pair),
    Leq(Pair),
    ShLeft,
    ShRight,
    UShRight,
    Add(Pair),
    Sub(Pair),
    Mul(Pair),
    Div(Pair),
    Mod,
    Neg(Kind),
    Comp,
    MovSp(i32),
    Jmp(i32),
    Jsr(i32),
    Jz(i32),
    Jnz(i32),
    Retn,
    /// Removes `size` bytes from the top but for `keep_size` of them at `keep_offset` into them.
    Destruct {
        size: u16,
        keep_offset: u16,
        keep_size: u16,
    },
    Not,
    DecISp(i32),
    IncISp(i32),
    CpDownBp {
        offset: i32,
        size: u16,
    },
    CpTopBp {
        offset: i32,
        size: u16,
    },
    DecIBp(i32),
    IncIBp(i32),
    /// Pushes the base pointer and sets it to the top: the globals' frame.
    SaveBp,
    RestoreBp,
    /// Saves the frame a delayed action will run in: `bp` bytes of the globals below the base
    /// pointer, `sp` bytes of the top, and the code `resume` bytes on (its type byte in NWN,
    /// 0x10: past this instruction and the jump over the action's code).
    StoreState {
        resume: u8,
        bp: i32,
        sp: i32,
    },
    Nop,
    /// Dragon Age's: waits `seconds` (popped) and then runs the state the `STORE_STATE` before it
    /// saved, through the host (the client's implementer schedules it).
    WaitFor,
    /// Dragon Age's: pops an int index and stores the value of `size` bytes on the top in that
    /// element of the array `offset` bytes from the top (CPSPTOAL) or the base (CPBPTOAL).
    CpSpToAl {
        offset: i32,
        size: u16,
    },
    CpBpToAl {
        offset: i32,
        size: u16,
    },
    /// Dragon Age's: pops an int index and pushes that element of the array `offset` bytes from
    /// the top (CPALTOPSP) or the base (CPALTOPBP).
    CpAlToPSp {
        offset: i32,
        size: u16,
    },
    CpAlToPBp {
        offset: i32,
        size: u16,
    },
    /// Dragon Age's: ends the run with success.
    AbortScript,
}

impl Op {
    /// Its length in a file, NWN's layout (an opcode and a type byte, then its operands): for
    /// laying out a script by hand.
    pub fn encoded_size(&self) -> u32 {
        match self {
            Op::CpDownSp { .. } | Op::CpTopSp { .. } | Op::CpDownBp { .. } | Op::CpTopBp { .. } => 8,
            Op::Const(Value::String(s)) => 4 + s.len() as u32,
            Op::Const(_) => 6,
            Op::Action { .. } => 5,
            Op::Equal(Pair::Structs(_)) | Op::NotEqual(Pair::Structs(_)) => 4,
            Op::MovSp(_)
            | Op::Jmp(_)
            | Op::Jsr(_)
            | Op::Jz(_)
            | Op::Jnz(_)
            | Op::DecISp(_)
            | Op::IncISp(_)
            | Op::DecIBp(_)
            | Op::IncIBp(_) => 6,
            Op::Destruct { .. } => 8,
            Op::StoreState { .. } => 10,
            Op::CpSpToAl { .. } | Op::CpBpToAl { .. } | Op::CpAlToPSp { .. } | Op::CpAlToPBp { .. } => 8,
            _ => 2,
        }
    }
}

/// An instruction and where it is, in bytes from the code's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Instruction {
    pub offset: u32,
    pub op: Op,
}

/// A compiled script's instructions, in order.
#[derive(Debug)]
pub struct Script {
    pub name: String,
    code: Vec<Instruction>,
    at: HashMap<u32, usize>,
}

impl Script {
    pub fn new(name: impl Into<String>, code: Vec<Instruction>) -> Self {
        let at = code.iter().enumerate().map(|(i, c)| (c.offset, i)).collect();
        Self {
            name: name.into(),
            code,
            at,
        }
    }

    /// A script laid out from its instructions alone, each after the last (for tests).
    pub fn assemble(name: impl Into<String>, ops: Vec<Op>) -> Self {
        let mut offset = 0;
        let code = ops
            .into_iter()
            .map(|op| {
                let here = offset;
                offset += op.encoded_size();
                Instruction { offset: here, op }
            })
            .collect();
        Self::new(name, code)
    }
}

/// A delayed action's frame, as the command that takes the action makes it of the `STORE_STATE` before it
/// ([`Machine::stack_pop_command`]): run later by [`Machine::resume`].
#[derive(Clone, Debug)]
pub struct SavedState {
    pub script: Arc<Script>,
    resume: usize,
    globals: Vec<Value>,
    locals: Vec<Value>,
    /// The calls' returns as the frame was taken (`StackPopCommand` 0x00A2FD10 copies the depth at VM +0x1750 and the
    /// returns at +0x175C, 0x00A2FE07..0x00A2FE6E), which `RunScriptSituation` (0x00A320B0) puts back (0x00A32141..
    /// 0x00A3219D) and runs on without the -1 a fresh run pushes (`RunLoadedScript`'s `keep` 1, 0x00A321E8).
    calls: Vec<usize>,
}

/// What the last `STORE_STATE` left on the machine for the command taking the action: the code it resumes at and its
/// two sizes (VM +0x195C, +0x1960, +0x1964, which `StackPopCommand` 0x00A2FD10 reads).
#[derive(Clone, Debug)]
struct StoredState {
    script: Arc<Script>,
    resume: usize,
    bp: i32,
    sp: i32,
}

/// Why a script stopped: the script, the instruction's offset, and what went wrong.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub script: String,
    pub offset: u32,
    pub what: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at 0x{:x}: {}", self.script, self.offset, self.what)
    }
}

impl std::error::Error for Error {}

/// The engine, as a script sees it: its commands by number.
pub trait Host {
    /// Carries out command `command`. Its `args` arguments are on top of the stack, the first on
    /// top (the compiler pushes them last first; a vector is three cells, z on top); the host
    /// pops them and pushes the result, if the command has one. A command taking an action
    /// makes its frame of the `STORE_STATE` before it with [`Machine::stack_pop_command`], once its other arguments are
    /// popped.
    fn call(&mut self, machine: &mut Machine, command: u16, args: u8) -> Result<(), String>;

    /// `WAITFOR`: runs `state` after `seconds`. None but the client's implementer does this.
    fn wait_for(&mut self, seconds: f32, state: SavedState) -> Result<(), String> {
        let _ = (seconds, state);
        Err("WAITFOR: this host does not wait".into())
    }
}

/// How many instructions the outermost run and every run nested in it may count together: the exe's loop adds one to
/// the machine's count before each instruction and fails the run when the count has reached 0x20000 (`ADD [ESI+0x60],1;
/// CMP [ESI+0x60],0x20000; JGE 0x00A31B95` at 0x00A3029B, the code -632), so 0x1FFFF instructions run.
const BUDGET: u64 = 0x20000;

/// How many return addresses every script running may hold together, the -1 that ends each run among them: the push
/// fails once the depth has reached 0x80 (`CVirtualMachine::PushBasePointer` 0x00A2D180, `CMP ECX,0x80` at 0x00A2D1A0).
const RETURNS_MAX: usize = 0x80;

/// How many scripts may be running at once, one inside another: the exe has ten slots, and neither loading a script
/// nor resuming one takes an eleventh (`CVirtualMachine::LoadScript` 0x00A2DDB0, `PushScript` 0x00A2DE20, its -0x279).
const MAX_NESTED: u32 = 10;

thread_local! {
    /// The scripts running now on this thread, all the machines' (the exe's one machine's count, +0x64).
    static NESTED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The instructions counted since the outermost run began, by it and by every run nested in it (the exe's one
    /// machine's count, +0x60).
    static SPENT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The return addresses held now by every script running (the exe's one machine's depth, +0x1750).
    static RETURNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A run counted among the scripts running, or refused, not begun, past the limit. The outermost run begins a new
/// instruction count and an empty return stack (`CVirtualMachine::RunScript` 0x00A31E70 zeroes +0x60 and +0x1750 only
/// at nesting level -1, 0x00A31EDB and 0x00A31EDE); a nested one goes on with the outer run's. When a run ends, the
/// return stack is as deep as when it began (a balanced end, or `RunLoadedScript`'s restore at 0x00A31E12).
fn nested(script: &str, run: impl FnOnce() -> Result<(), Error>) -> Result<(), Error> {
    let depth = NESTED.get();
    if depth >= MAX_NESTED {
        return Err(Error {
            script: script.to_owned(),
            offset: 0,
            what: format!("{depth} scripts are already running"),
        });
    }
    if depth == 0 {
        SPENT.set(0);
        RETURNS.set(0);
    }
    let returns = RETURNS.get();
    NESTED.set(depth + 1);
    let result = run();
    NESTED.set(depth);
    RETURNS.set(returns);
    result
}

/// The machine: a stack of cells, its base pointer, its calls' returns.
#[derive(Debug)]
pub struct Machine {
    stack: Vec<Value>,
    bp: usize,
    calls: Vec<usize>,
    state: Option<StoredState>,
    /// The instructions a run may take.
    pub budget: u64,
    /// The object the script runs for: what `OBJECT_SELF` is.
    pub caller: u32,
    /// The script running (`GetCurrentScriptName`).
    pub script: String,
    /// The run's delay flag, the byte at VM +0x1758 that `RunLoadedScript` sets to 1 (0x00A31D59) and a DELAY the
    /// implementer took clears (0x00A31AF4): a script that has handed its frame on leaves nothing of its stack.
    delayed: bool,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            bp: 0,
            calls: Vec::new(),
            state: None,
            budget: BUDGET,
            caller: OBJECT_INVALID,
            script: String::new(),
            delayed: false,
        }
    }
}

/// The highest array index the exe's element reads and writes take (an unsigned `cmp 0x400`,
/// 0x00A2F8C8): beyond it, or negative, the script fails (-649).
const ARRAY_INDEX_MAX: i32 = 1024;

/// The most cells `SaveStack` keeps of the globals, and of the locals: its `cmp 0x10000` (0x00A2FBCD, 0x00A2FBEB).
const SAVED_CELLS_MAX: i32 = 0x10000;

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

/// An array index as the exe's element instructions take it.
fn array_index(index: i32) -> Result<usize, String> {
    if (0..=ARRAY_INDEX_MAX).contains(&index) {
        Ok(index as usize)
    } else {
        Err(format!("array index {index} out of 0 to {ARRAY_INDEX_MAX} (-649)"))
    }
}

impl Machine {
    /// Runs a script from its first instruction until it returns from its outermost call.
    pub fn run(&mut self, script: &Arc<Script>, host: &mut dyn Host) -> Result<(), Error> {
        self.stack.clear();
        self.bp = 0;
        self.calls.clear();
        self.delayed = false;
        let result = nested(&script.name, || {
            // The -1 that ends the run is a return address like any other, pushed with no test (0x00A31D66).
            RETURNS.set(RETURNS.get() + 1);
            self.execute(script, 0, host)
        });
        self.run_loaded_script(0, 0, &result); // 0x00A31FAE, RunScript's call
        result
    }

    /// What `RunLoadedScript` (0x00A31D00) does once the chunk has run, with the stack's size and the base pointer as the run
    /// began (`entry_len`, `entry_bp`: 0x00A31D34, 0x00A31D49): where the run failed (a negative result, 0x00A31DA8) or its
    /// delay flag was cleared (0x00A31E25), the stack goes back to its size at the start and the base pointer to its own
    /// (0x00A31DFA..0x00A31E12, 0x00A31E2C..0x00A31E42); the failure itself is the `Error` the run returns, which the caller
    /// logs, where the exe tells the implementer (slot 0x10, 0x00A31DF8). The other test there, the depth at +0x1750 against
    /// the one `RunScript` set at +0x1754 (0x00A31DB9, 0x00A31DBF), is the call depth: JSR pushes its return address on that
    /// stack with `PushBasePointer` (0x00A2D180, from 0x00A30A6E) and RETN pops it with `PopBasePointer` (0x00A2D140, from
    /// 0x00A30A26), `RunLoadedScript` having pushed the -1 that ends the run (0x00A31D64). SAVEBP and RESTOREBP keep the
    /// value stack's base (+0x173c), not that depth. A run here ends when RETN finds `calls` empty, which is that -1, so the
    /// depth is the one it began at and the test never fires. The pair at +0x58/+0x5C that `RunLoadedScript` zeroes (0x00A31D53,
    /// 0x00A31D56) is `RunScript`'s to fill (0x00A3202F), and [`Machine::return_integer`] reads it off the stack.
    fn run_loaded_script(&mut self, entry_len: usize, entry_bp: usize, result: &Result<(), Error>) {
        if result.is_err() || self.delayed {
            self.stack.truncate(entry_len);
            self.bp = entry_bp;
        }
    }

    /// Runs a delayed action in the frame its `STORE_STATE` saved.
    pub fn resume(&mut self, saved: SavedState, host: &mut dyn Host) -> Result<(), Error> {
        self.bp = saved.globals.len();
        self.stack = saved.globals;
        self.stack.extend(saved.locals);
        self.calls = saved.calls;
        self.delayed = false;
        let script = saved.script;
        let (entry_len, entry_bp) = (self.stack.len(), self.bp);
        let result = nested(&script.name, || {
            // `RunScriptSituation` 0x00A320B0 begins a new instruction count (0x00A32114) and takes the state's return
            // addresses for the machine's (0x00A32146), the -1 of the run the state was cut from among them.
            SPENT.set(0);
            RETURNS.set(self.calls.len() + 1);
            self.execute(&script, saved.resume, host)
        });
        self.run_loaded_script(entry_len, entry_bp, &result); // 0x00A321ED, RunScriptSituation's call
        result
    }

    /// `CVirtualMachineStack::SaveStack` (0x00A2FB90), as `StackPopCommand` (0x00A2FD10) calls it for `STORE_STATE`:
    /// the cells a delayed action keeps, `bp` bytes of the globals below the base pointer and `sp` bytes of the top of
    /// the stack, each counted in cells (`SAR 2`, 0x00A2FBA9). Both zero keeps the whole stack, the globals all below
    /// the base pointer and the locals all above it (0x00A2FBC5). Each count is held to 0 through [`SAVED_CELLS_MAX`]
    /// (0x00A2FBCD, 0x00A2FBEB) and the globals to those the base pointer has below it (0x00A2FBE5); the locals are
    /// not held to the stack (the exe copies from before its cells), so more than it has fails the script here.
    /// Each cell is copied as any cell is (`CopyCellValue` 0x00A2D610 to `CopyValue` 0x00A2D4E0): a string is its own
    /// copy, an array another reference to the same elements (`ScriptArray::ScriptArray_copy` 0x00A2D260), so the state
    /// and the script it was cut from hold one array.
    fn save_stack(&self, sp: i32, bp: i32) -> Result<(Vec<Value>, Vec<Value>), String> {
        let size = i32::try_from(self.stack.len()).map_err(|_| "STORE_STATE's stack")?;
        let base = i32::try_from(self.bp).map_err(|_| "STORE_STATE's base pointer")?;
        if base > size {
            return Err("STORE_STATE's base pointer past the stack".into());
        }
        let (mut locals, mut globals) = (sp >> 2, bp >> 2);
        if locals == 0 && globals == 0 {
            (globals, locals) = (base, size - base);
        }
        let globals = usize::try_from(globals.clamp(0, SAVED_CELLS_MAX))
            .unwrap_or(0)
            .min(self.bp);
        let locals = usize::try_from(locals.clamp(0, SAVED_CELLS_MAX)).unwrap_or(0);
        let l = self
            .stack
            .len()
            .checked_sub(locals)
            .ok_or("STORE_STATE's locals past the stack")?;
        Ok((
            self.stack[self.bp - globals..self.bp].to_vec(),
            self.stack[l..].to_vec(),
        ))
    }

    /// `CVirtualMachine::StackPopCommand` (0x00A2FD10): the frame a command taking an action (or WAITFOR) makes of the
    /// last `STORE_STATE`. The cells are copied now, as the command runs (`SaveStack` 0x00A2FB90 at 0x00A2FDC7, with
    /// that `STORE_STATE`'s two sizes), so a global the command's other arguments changed is saved changed; with them
    /// the code to resume at (+0x195C into the situation's +8, 0x00A2FD6D), the script (its name, 0x00A2FDE5) and the
    /// calls' returns (0x00A2FDFA..0x00A2FE6E). The run's entry depth it keeps too (+0x1754, 0x00A2FDEC) is the depth
    /// `RunLoadedScript` tests, which a run here never leaves ([`Machine::run_loaded_script`]).
    ///
    /// Left: the exe's two heap holders and their wiring (the 0x240-byte situation 0x00A2FD39, its +0x214 zeroed
    /// 0x00A2FD65, the stack's handle 0x00A2FD86, the 0x18-byte stack 0x00A2FD92 and its machine pointer 0x00A2FDB1),
    /// which an owned [`SavedState`] has no part of. The exe answers 1 whatever it finds (0x00A2FE70) and leaves the
    /// three `STORE_STATE` fields set; here the stored state is taken, and a pop with none stored, or with more locals
    /// asked than the stack has, fails the script: compiled code has a `STORE_STATE` before every such command, its
    /// sizes those of the stack it stands on, so neither is met.
    pub fn stack_pop_command(&mut self) -> Result<SavedState, String> {
        let stored = self.state.take().ok_or("no STORE_STATE before the action")?;
        let (globals, locals) = self.save_stack(stored.sp, stored.bp)?;
        Ok(SavedState {
            script: stored.script,
            resume: stored.resume,
            globals,
            locals,
            calls: self.calls.clone(),
        })
    }

    /// The stack as it stands (what a script left: a conditional's answer).
    pub fn stack(&self) -> &[Value] {
        &self.stack
    }

    /// Whether the run left the stack as `CVirtualMachine::RunScript` (0x00A31E70) accepts: where it began or with one cell more,
    /// a returned value (0x00A3201B the count one past the saved, 0x00A32061 the count as saved). Any other count makes RunScript
    /// answer 0 (0x00A32075), the script not run as far as its caller can tell. A run's stack starts empty here, so no more than one cell.
    pub fn left_balanced(&self) -> bool {
        self.stack.len() <= 1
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
    /// into a cell of its own, as a `Value` owns its), `Resource` 0x00A2D890, `Object` 0x00A2D980, `NewArray` 0x00A2F140
    /// (an empty array of its own, [`Value::array`]) and `Vector` 0x00A2D6D0 ([`Machine::push_vector`], x first). The exe's push cannot fail
    /// but by memory; the stack grows without a limit here as there.
    pub fn push(&mut self, value: Value) {
        self.stack.push(value);
    }

    /// Pops the top cell, whatever it is (`StackPopValue` 0x00A2F720, which hands the cell's type and value on); an empty
    /// stack is an error (the exe answers 0 for `count < 1`, and the command then returns -639).
    pub fn pop(&mut self) -> Result<Value, String> {
        self.stack.pop().ok_or_else(|| "the stack is empty".to_owned())
    }

    /// `StackPopCells` (0x00A2F780): `count` cells dropped at once, where the stack holds more than `count` (the exe's
    /// `count - 1 < depth`) and `count` is above 0; an error otherwise, the stack untouched.
    pub fn pop_cells(&mut self, count: i32) -> Result<(), String> {
        match usize::try_from(count) {
            Ok(n) if n > 0 && n <= self.stack.len() => {
                self.stack.truncate(self.stack.len() - n);
                Ok(())
            }
            _ => Err(format!("{count} cells popped from a stack of {}", self.stack.len())),
        }
    }

    /// `StackPopInteger` (0x00A2F3C0): the top cell must be an int (type 3), or the pop fails and the script with it
    /// (-639), the cell left where it is: the type is tested before `CVirtualMachineStack::Truncate` takes the cell.
    /// `pop_float` is `StackPopFloat` 0x00A2F410 (type 4), `pop_string` `StackPopString` 0x00A2F4C0 and
    /// `StackPopResource` 0x00A2F5F0, `pop_object` `StackPopObject` 0x00A2F6D0 (type 6), each of the same shape, and
    /// `pop_vector` `StackPopVector` 0x00A2F460, three float pops (z, y, x in turn) that stop at the first to fail, the
    /// floats above it taken. The exe's pop of a string asks its cell's tag to be 5 and a resource's 0x60, each refusing
    /// the other's (`pop_string`, `stack_pop_resource`).
    pub fn pop_int(&mut self) -> Result<i32, String> {
        match self.stack.last() {
            Some(v) => match v.int() {
                Some(n) => {
                    self.stack.pop();
                    Ok(n)
                }
                None => Err(format!("an int wanted, {v:?} found")),
            },
            None => Err("the stack is empty".to_owned()),
        }
    }

    pub fn pop_float(&mut self) -> Result<f32, String> {
        match self.stack.last() {
            Some(v) => match v.float() {
                Some(n) => {
                    self.stack.pop();
                    Ok(n)
                }
                None => Err(format!("a float wanted, {v:?} found")),
            },
            None => Err("the stack is empty".to_owned()),
        }
    }

    /// `StackPopString` (0x00A2F4C0): the top cell's tag must be 5, a string (`CMP [cell type],5` at 0x00A2F4E7); any other, a
    /// resource's 0x60 included, fails the pop and the script with it (-639), the stack untouched.
    pub fn pop_string(&mut self) -> Result<Arc<str>, String> {
        match self.stack.last() {
            Some(Value::String(_)) => match self.pop()? {
                Value::String(s) => Ok(s),
                _ => unreachable!("the top cell was a string"),
            },
            Some(v) => Err(format!("a string wanted, {v:?} found")),
            None => Err("the stack is empty".to_owned()),
        }
    }

    /// `StackPopResource` (0x00A2F5F0): the top cell's tag must be 0x60, a resource (`CMP [cell type],0x60` and the `JNZ`
    /// at 0x00A2F61B); a string's 5 fails the pop and the script with it (-639), the stack untouched.
    pub fn stack_pop_resource(&mut self) -> Result<Arc<str>, String> {
        match self.stack.last() {
            Some(Value::Resource(_)) => match self.pop()? {
                Value::Resource(s) => Ok(s),
                _ => unreachable!("the top cell was a resource"),
            },
            Some(v) => Err(format!("a resource wanted, {v:?} found")),
            None => Err("the stack is empty".to_owned()),
        }
    }

    pub fn pop_object(&mut self) -> Result<u32, String> {
        match self.stack.last() {
            Some(v) => match v.object() {
                Some(n) => {
                    self.stack.pop();
                    Ok(n)
                }
                None => Err(format!("an object wanted, {v:?} found")),
            },
            None => Err("the stack is empty".to_owned()),
        }
    }

    /// A vector, its x pushed first and z on top.
    pub fn pop_vector(&mut self) -> Result<Vec3, String> {
        let z = self.pop_float()?;
        let y = self.pop_float()?;
        let x = self.pop_float()?;
        Ok(Vec3::new(x, y, z))
    }

    pub fn push_vector(&mut self, Vec3 { x, y, z }: Vec3) {
        self.stack.extend([Value::Float(x), Value::Float(y), Value::Float(z)]);
    }

    fn execute(&mut self, script: &Arc<Script>, mut at: usize, host: &mut dyn Host) -> Result<(), Error> {
        self.script.clone_from(&script.name);
        loop {
            let Some(instruction) = script.code.get(at) else {
                return Err(self.fail(script, script.code.last().map_or(0, |c| c.offset), "ran off the end"));
            };
            // One count for the outermost run and all inside it, added before the instruction and tested at once
            // (0x00A3029B): the instruction that brings it to the limit is not run. A nested run that ends so leaves the
            // count there, and the run that started it fails at its own next instruction.
            let spent = SPENT.get() + 1;
            SPENT.set(spent);
            if spent >= self.budget {
                return Err(self.fail(script, instruction.offset, "out of instructions (a loop?) (-632)"));
            }
            match self.step(script, at, host) {
                Ok(Some(next)) => at = next,
                Ok(None) => return Ok(()),
                Err(what) => return Err(self.fail(script, instruction.offset, &what)),
            }
        }
    }

    fn fail(&self, script: &Script, offset: u32, what: &str) -> Error {
        Error {
            script: script.name.clone(),
            offset,
            what: what.to_owned(),
        }
    }

    /// The cell `offset` bytes from the top (negative, as the instructions give it).
    fn cell_from_top(&self, offset: i32) -> Result<usize, String> {
        let cells = offset / 4;
        let at = self.stack.len() as i64 + i64::from(cells);
        usize::try_from(at)
            .ok()
            .filter(|a| *a < self.stack.len())
            .ok_or_else(|| format!("stack offset {offset} is outside the stack"))
    }

    /// The cell `offset` bytes from the base pointer.
    fn cell_from_bp(&self, offset: i32) -> Result<usize, String> {
        let at = self.bp as i64 + i64::from(offset / 4);
        usize::try_from(at)
            .ok()
            .filter(|a| *a < self.stack.len())
            .ok_or_else(|| format!("base pointer offset {offset} is outside the stack"))
    }

    fn jump(script: &Script, from: u32, by: i32) -> Result<usize, String> {
        let target = i64::from(from) + i64::from(by);
        u32::try_from(target)
            .ok()
            .and_then(|t| script.at.get(&t).copied())
            .ok_or_else(|| format!("a jump to {target}, no instruction there"))
    }

    /// One instruction: the next to run, or None when the outermost call has returned.
    fn step(&mut self, script: &Arc<Script>, at: usize, host: &mut dyn Host) -> Result<Option<usize>, String> {
        let instruction = &script.code[at];
        let next = at + 1;
        match &instruction.op {
            Op::CpDownSp { offset, size } => {
                let cells = usize::from(*size / 4);
                let to = self.cell_from_top(*offset)?;
                let from = self.stack.len().checked_sub(cells).ok_or("CPDOWNSP past the stack")?;
                for i in 0..cells {
                    self.stack[to + i] = self.stack[from + i].clone();
                }
            }
            Op::RsAdd(kind) => self.stack.push(kind.default_value()),
            Op::CpTopSp { offset, size } => {
                let from = self.cell_from_top(*offset)?;
                let cells = usize::from(*size / 4);
                let copied: Vec<Value> = self
                    .stack
                    .get(from..from + cells)
                    .ok_or("CPTOPSP past the stack")?
                    .to_vec();
                self.stack.extend(copied);
            }
            // The compiler's OBJECT_SELF (CONST of type 6, operand 0, 0x00A301B0 case 4): the run's own object, -1 with none. The
            // decoder makes it; a constant is otherwise an object as it stands (the pool begins at 1, so an id may be 0 or 1's).
            Op::SelfObject => self.stack.push(Value::Object(self.caller)),
            Op::Const(value) => self.stack.push(value.clone()),
            Op::Action { command, args } => host.call(self, *command, *args)?,
            Op::LogAnd => self.ints(|a, b| i32::from(a != 0 && b != 0))?,
            Op::LogOr => self.ints(|a, b| i32::from(a != 0 || b != 0))?,
            Op::IncOr => self.ints(|a, b| a | b)?,
            Op::ExcOr => self.ints(|a, b| a ^ b)?,
            Op::BoolAnd => self.ints(|a, b| a & b)?,
            Op::Equal(pair) => {
                let same = self.same(*pair)?;
                self.stack.push(Value::Int(i32::from(same)));
            }
            Op::NotEqual(pair) => {
                let same = self.same(*pair)?;
                self.stack.push(Value::Int(i32::from(!same)));
            }
            Op::Geq(pair) => self.compare(*pair, |o| o.is_ge())?,
            Op::Gt(pair) => self.compare(*pair, |o| o.is_gt())?,
            Op::Lt(pair) => self.compare(*pair, |o| o.is_lt())?,
            Op::Leq(pair) => self.compare(*pair, |o| o.is_le())?,
            Op::ShLeft => self.ints(|a, b| a.wrapping_shl(b as u32))?,
            Op::ShRight => self.ints(|a, b| a.wrapping_shr(b as u32))?,
            Op::UShRight => self.ints(|a, b| ((a as u32).wrapping_shr(b as u32)) as i32)?,
            Op::Add(pair) => self.arithmetic(*pair, Arith::Add)?,
            Op::Sub(pair) => self.arithmetic(*pair, Arith::Sub)?,
            Op::Mul(pair) => self.arithmetic(*pair, Arith::Mul)?,
            Op::Div(pair) => self.arithmetic(*pair, Arith::Div)?,
            Op::Mod => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                // MOD's divisor is tested before the IDIV (`TEST ECX,ECX; JZ 0x00A31BD8` at 0x00A316BA).
                if b == 0 {
                    return Err(DIVISION_BY_ZERO.into());
                }
                self.stack.push(Value::Int(a.wrapping_rem(b)));
            }
            Op::Neg(Kind::Int) => {
                let a = self.pop_int()?;
                self.stack.push(Value::Int(a.wrapping_neg()));
            }
            Op::Neg(Kind::Float) => {
                let a = self.pop_float()?;
                self.stack.push(Value::Float(-a));
            }
            Op::Neg(kind) => return Err(format!("NEG of {kind:?}")),
            Op::Comp => {
                let a = self.pop_int()?;
                self.stack.push(Value::Int(!a));
            }
            Op::MovSp(offset) => {
                let cells = usize::try_from(-offset / 4).map_err(|_| format!("MOVSP by {offset}"))?;
                let keep = self.stack.len().checked_sub(cells).ok_or("MOVSP past the stack")?;
                self.stack.truncate(keep);
            }
            Op::Jmp(by) => return Self::jump(script, instruction.offset, *by).map(Some),
            Op::Jsr(by) => {
                // `PushBasePointer` 0x00A2D180 stores the address, then answers whether the depth is still below 0x80; JSR
                // ends the run with -638 when it is not (`JZ 0x00A31BBA` at 0x00A30A75).
                self.calls.push(next);
                let depth = RETURNS.get() + 1;
                RETURNS.set(depth);
                if depth >= RETURNS_MAX {
                    return Err(format!("{RETURNS_MAX} return addresses (-638)"));
                }
                return Self::jump(script, instruction.offset, *by).map(Some);
            }
            Op::Jz(by) => {
                if self.pop_int()? == 0 {
                    return Self::jump(script, instruction.offset, *by).map(Some);
                }
            }
            Op::Jnz(by) => {
                if self.pop_int()? != 0 {
                    return Self::jump(script, instruction.offset, *by).map(Some);
                }
            }
            Op::Retn => {
                RETURNS.set(RETURNS.get().saturating_sub(1)); // `PopBasePointer` 0x00A2D140
                return Ok(self.calls.pop());
            }
            Op::Destruct {
                size,
                keep_offset,
                keep_size,
            } => {
                let start = self
                    .stack
                    .len()
                    .checked_sub(usize::from(*size / 4))
                    .ok_or("DESTRUCT past the stack")?;
                let from = start + usize::from(*keep_offset / 4);
                let kept: Vec<Value> = self
                    .stack
                    .get(from..from + usize::from(*keep_size / 4))
                    .ok_or("DESTRUCT keeps past the stack")?
                    .to_vec();
                self.stack.truncate(start);
                self.stack.extend(kept);
            }
            Op::Not => {
                let a = self.pop_int()?;
                self.stack.push(Value::Int(i32::from(a == 0)));
            }
            Op::DecISp(offset) => self.add_to(self.cell_from_top(*offset)?, -1)?,
            Op::IncISp(offset) => self.add_to(self.cell_from_top(*offset)?, 1)?,
            Op::CpDownBp { offset, size } => {
                let cells = usize::from(*size / 4);
                let to = self.cell_from_bp(*offset)?;
                let from = self.stack.len().checked_sub(cells).ok_or("CPDOWNBP past the stack")?;
                for i in 0..cells {
                    self.stack[to + i] = self.stack[from + i].clone();
                }
            }
            Op::CpTopBp { offset, size } => {
                let from = self.cell_from_bp(*offset)?;
                let cells = usize::from(*size / 4);
                let copied: Vec<Value> = self
                    .stack
                    .get(from..from + cells)
                    .ok_or("CPTOPBP past the stack")?
                    .to_vec();
                self.stack.extend(copied);
            }
            Op::DecIBp(offset) => self.add_to(self.cell_from_bp(*offset)?, -1)?,
            Op::IncIBp(offset) => self.add_to(self.cell_from_bp(*offset)?, 1)?,
            // The opcode loop is `CVirtualMachine::RunScriptChunk` (0x00A301B0); WAITUNTIL (0x2F) and STOREWAITUNTILTIMER (0x36) are not run, no shipped file has them. SAVEBP (0x00a30f5a): the stack's size is taken before the old base pointer is pushed, and becomes the
            // base pointer: BP names the saved cell, so `CPTOPBP -4` (0x00a307fd: BP minus the offset's cells, as
            // CPTOPSP counts from SP) is the last global, not the saved BP (#239: den600pt_bigfight's resource global).
            Op::SaveBp => {
                let base = self.stack.len();
                self.stack.push(Value::Int(self.bp as i32));
                self.bp = base;
            }
            Op::RestoreBp => {
                let bp = self.pop_int()?;
                self.bp = usize::try_from(bp).map_err(|_| format!("RESTOREBP to {bp}"))?;
            }
            Op::StoreState { resume, bp, sp } => {
                // Only kept: the frame is made when the command pops it ([`Machine::stack_pop_command`]).
                let resume = Self::jump(script, instruction.offset, i32::from(*resume))?;
                self.state = Some(StoredState {
                    script: script.clone(),
                    resume,
                    bp: *bp,
                    sp: *sp,
                });
            }
            Op::Nop => {}
            Op::WaitFor => {
                let seconds = self.pop_float()?;
                let state = self.stack_pop_command()?; // 0x00A31A07
                host.wait_for(seconds, state)?;
                // The implementer took the frame (0x00A31AF4 clears the byte at +0x1758): the run keeps nothing on the stack.
                self.delayed = true;
            }
            // The array's cell is counted before the index is popped, the index still on the stack
            // (lib-agent-2, from the exe: 0x00A30638, 0x00A308A5).
            Op::CpSpToAl { offset, size } | Op::CpBpToAl { offset, size } => {
                let at = if matches!(instruction.op, Op::CpSpToAl { .. }) {
                    self.cell_from_top(*offset)?
                } else {
                    self.cell_from_bp(*offset)?
                };
                let index = array_index(self.pop_int()?)?;
                let cells = usize::from(*size / 4).max(1);
                let value = self
                    .stack
                    .get(self.stack.len().saturating_sub(cells))
                    .cloned()
                    .ok_or("an array store past the stack")?;
                match &self.stack[at] {
                    // The array store 0x00A2EC20 (DAOLib dev/NCS.md): an index above 1024 fails the run (above, 0x00A2EC7A);
                    // a value whose type is not the array's element type (the tag mapped by 0x00A2D010, compared at
                    // 0x00A2ECA8, the mismatch jumping to 0x00A2EE30) is not stored and the store still succeeds (the function returns 1);
                    // a write past the end grows the array to index + 1 with the resize helper, and the gap is
                    // filled with 0: for the object, string, resource and structure arrays that is 0x0063D330 =
                    // 0x005D26E0(n, 0), so an object's gap is the id 0, not OBJECT_INVALID, and a string's gap a
                    // null (read as an empty one). The int and float arrays resize with 0x005AE960 (`vector<int>::resize(n, 0)`,
                    // called at 0x00A2ECEE) and 0x00534B10 (`vector<float>::resize(n, 0)`, at 0x00A2ED30): the same 0 fill.
                    Value::Array(tag, _)
                        if crate::scripting::value::element_kind(*tag).map(Kind::byte) != Some(value.type_byte()) => {} // CALL 0x00A2D010 at 0x00A2EC9E, CMP at 0x00A2ECA8
                    // The element is written into the vector every copy of the array shares (the cell's `ScriptArray`
                    // points at the one `ScriptArrayRef`, 0x00A2D260): a script reads it through any of them.
                    Value::Array(tag, elements) => {
                        let gap = match crate::scripting::value::element_kind(*tag) {
                            Some(Kind::Object) => Value::Object(0),
                            Some(kind) => kind.default_value(),
                            None => value.clone(),
                        };
                        elements.store(index, value, gap);
                    }
                    v => return Err(format!("an array wanted, {v:?} found")),
                }
            }
            Op::CpAlToPSp { offset, .. } | Op::CpAlToPBp { offset, .. } => {
                let at = if matches!(instruction.op, Op::CpAlToPSp { .. }) {
                    self.cell_from_top(*offset)?
                } else {
                    self.cell_from_bp(*offset)?
                };
                let index = array_index(self.pop_int()?)?;
                // An element past the array's end reads as its type's zero (OBJECT_INVALID for an
                // object; an empty string; a null structure), as the exe's element read
                // (0x00A2F840) pushes the type's default first (lib-agent-2's reading): the scripts
                // take `GetNearestObjectByTag(...)[0]` and test it with IsObjectValid
                // (cir000ip_fade_jump, on a portal with no waypoint of its tag).
                let element = match &self.stack[at] {
                    Value::Array(tag, elements) => elements
                        .get(index)
                        .or_else(|| crate::scripting::value::element_kind(*tag).map(Kind::default_value)),
                    v => return Err(format!("an array wanted, {v:?} found")),
                };
                self.stack
                    .push(element.ok_or_else(|| format!("array element {index} is not there"))?);
            }
            Op::AbortScript => return Ok(None),
        }
        Ok(Some(next))
    }

    fn ints(&mut self, f: impl Fn(i32, i32) -> i32) -> Result<(), String> {
        let b = self.pop_int()?;
        let a = self.pop_int()?;
        self.stack.push(Value::Int(f(a, b)));
        Ok(())
    }

    fn add_to(&mut self, at: usize, by: i32) -> Result<(), String> {
        match &mut self.stack[at] {
            Value::Int(i) => {
                *i = i.wrapping_add(by);
                Ok(())
            }
            v => Err(format!("an int wanted to step, {v:?} found")),
        }
    }

    /// Pops two operands and says whether they are equal, as EQUAL and NEQUAL compare them (0x00A30B18 to 0x00A30C1D):
    /// cell by cell from the top down, each by its own tag ([`same_cell`]), stopping at the first pair that differs
    /// (`CMP BL,1; JNZ` at 0x00A30B18), so a cell the comparison cannot take ends the run only when it is reached.
    fn same(&mut self, pair: Pair) -> Result<bool, String> {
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
        let (a, b) = self.stack[start..].split_at(cells);
        let mut same = true;
        for (a, b) in a.iter().zip(b).rev() {
            if !same_cell(a, b)? {
                same = false;
                break;
            }
        }
        self.stack.truncate(start);
        Ok(same)
    }

    /// Pops two numbers and pushes how they order by `f`.
    fn compare(&mut self, pair: Pair, f: impl Fn(std::cmp::Ordering) -> bool) -> Result<(), String> {
        let order = match pair {
            Pair::IntInt => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                a.cmp(&b)
            }
            Pair::FloatFloat => {
                let b = self.pop_float()?;
                let a = self.pop_float()?;
                a.partial_cmp(&b).ok_or("a comparison with NaN")?
            }
            other => return Err(format!("an order of {other:?}")),
        };
        self.stack.push(Value::Int(i32::from(f(order))));
        Ok(())
    }

    fn arithmetic(&mut self, pair: Pair, op: Arith) -> Result<(), String> {
        match pair {
            Pair::IntInt => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                let v = match op {
                    Arith::Add => a.wrapping_add(b),
                    Arith::Sub => a.wrapping_sub(b),
                    Arith::Mul => a.wrapping_mul(b),
                    // `TEST ECX,ECX; JZ 0x00A31BD8` at 0x00A313A2, before the IDIV.
                    Arith::Div if b == 0 => return Err(DIVISION_BY_ZERO.into()),
                    Arith::Div => a.wrapping_div(b),
                };
                self.stack.push(Value::Int(v));
            }
            Pair::FloatFloat | Pair::IntFloat | Pair::FloatInt => {
                let number = |v: Value| match v {
                    Value::Int(i) => Ok(i as f32),
                    Value::Float(f) => Ok(f),
                    v => Err(format!("a number wanted, {v:?} found")),
                };
                let b = number(self.pop()?)?;
                let a = number(self.pop()?)?;
                if op == Arith::Div {
                    nonzero_divisor(b)?; // 0x00A3164E, an int divisor already made a float (FILD at 0x00A31598)
                }
                self.stack.push(Value::Float(op.floats(a, b)));
            }
            Pair::StringString if op == Arith::Add => {
                let b = self.pop_string()?;
                let a = self.pop_string()?;
                self.stack.push(Value::String(Arc::from(format!("{a}{b}"))));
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
enum Arith {
    Add,
    Sub,
    Mul,
    Div,
}

impl Arith {
    fn floats(self, a: f32, b: f32) -> f32 {
        match self {
            Arith::Add => a + b,
            Arith::Sub => a - b,
            Arith::Mul => a * b,
            Arith::Div => a / b,
        }
    }
}

/// Whether two cells are equal to EQUAL and NEQUAL. A string or a resource cell (tags 5 and 0x60, tested at 0x00A30B93
/// and 0x00A30B98) is compared by `ECBase::ECString::EqualsNoCase` 0x004C0A50 (the CALL at 0x00A30BFE): the same length,
/// then `WideEqualNoCase` 0x004C0350, which folds A to Z and no other letter. The compiler types a resource as a string,
/// so one side may be a resource and the other a string (gen00tr_talk's `rDialogOverride != NONE`): the texts are
/// compared whichever each is. An int, a float, an object and an engine structure are compared by value. A cell of
/// any other tag, an array's among them, has no case: the tag less 0x10 is above 9 and the run ends with -648 (`JA
/// 0x00A31BCF` at 0x00A30BAA), so no two arrays are ever compared by a script.
fn same_cell(a: &Value, b: &Value) -> Result<bool, String> {
    Ok(match (a, b) {
        (Value::String(a) | Value::Resource(a), Value::String(b) | Value::Resource(b)) => a.eq_ignore_ascii_case(b),
        (_, Value::Array(tag, _)) => return Err(format!("a comparison of a cell tagged {tag:#x} (-648)")),
        _ => a == b,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::commands::names::{PRINT_FLOAT, PRINT_OBJECT, PRINT_STRING, PRINT_VECTOR};

    /// StackPopString (0x00A2F4C0) takes a string cell (tag 5, 0x00A2F4E7) and StackPopResource (0x00A2F5F0) a resource's (tag 0x60,
    /// 0x00A2F61B): each refuses the other's, and a refused pop leaves the stack as it was.
    #[test]
    fn stack_pop_string_and_stack_pop_resource_refuse_each_others_cells() {
        let mut m = Machine::default();
        m.push(Value::Resource(Arc::from("a.ncs")));
        assert!(m.pop_string().is_err());
        assert_eq!(m.stack(), [Value::Resource(Arc::from("a.ncs"))], "untouched");
        assert_eq!(&*m.stack_pop_resource().unwrap(), "a.ncs");
        m.push(Value::String(Arc::from("a")));
        assert!(m.stack_pop_resource().is_err());
        assert_eq!(m.stack(), [Value::String(Arc::from("a"))], "untouched");
        assert_eq!(&*m.pop_string().unwrap(), "a");
        m.push(Value::Int(1));
        assert!(m.pop_string().is_err() && m.stack_pop_resource().is_err());
        assert!(m.stack().len() == 1, "an int is neither");
        m.pop_int().unwrap();
        assert!(
            m.pop_string().is_err() && m.stack_pop_resource().is_err(),
            "an empty stack is neither"
        );
    }

    /// StackPopString (0x00A2F4C0) on an empty stack: the count is not above 0 (`TEST ESI,ESI; JG` at 0x00A2F4D3), so it
    /// answers 0 and the stack stays empty.
    #[test]
    fn stack_pop_string_fails_on_an_empty_stack() {
        let mut m = Machine::default();
        assert!(m.pop_string().is_err());
        assert!(m.stack().is_empty());
    }

    /// StackPopString (0x00A2F4C0) refuses a top cell whose tag is not 5 (`CMP [type],5; JNZ` at 0x00A2F4E7): it answers 0
    /// before Truncate, so the stack, the refused cell included, is as it was.
    #[test]
    fn stack_pop_string_refuses_a_cell_not_a_string_and_leaves_the_stack() {
        let others = [
            Value::Int(5),
            Value::Float(1.5),
            Value::Object(7),
            Value::Resource(Arc::from("a")),
            Value::array(0x42, vec![Value::String(Arc::from("a"))]),
        ];
        for other in others {
            let mut m = Machine::default();
            m.push(Value::String(Arc::from("under")));
            m.push(other.clone());
            assert!(m.pop_string().is_err(), "{other:?} is not a string");
            assert_eq!(m.stack(), [Value::String(Arc::from("under")), other], "untouched");
        }
    }

    /// StackPopString (0x00A2F4C0) on a string cell copies the cell's string into the caller's (operator= at 0x00A2F4FB)
    /// and answers 1 (0x00A2F509); the empty string is a string like any other.
    #[test]
    fn stack_pop_string_hands_over_the_top_cells_string() {
        let mut m = Machine::default();
        m.push(Value::String(Arc::from("hello")));
        assert_eq!(&*m.pop_string().unwrap(), "hello");
        m.push(Value::String(Arc::from("")));
        assert_eq!(&*m.pop_string().unwrap(), "");
    }

    /// StackPopString (0x00A2F4C0) truncates the stack to count - 1 (Truncate 0x00A2F390 called at 0x00A2F503): only the
    /// top cell goes, those under it, a string included, stay in order and the next pop takes the one beneath.
    #[test]
    fn stack_pop_string_removes_only_the_top_cell() {
        let mut m = Machine::default();
        m.push(Value::Int(1));
        m.push(Value::String(Arc::from("b")));
        m.push(Value::String(Arc::from("c")));
        assert_eq!(&*m.pop_string().unwrap(), "c");
        assert_eq!(m.stack(), [Value::Int(1), Value::String(Arc::from("b"))]);
        assert_eq!(&*m.pop_string().unwrap(), "b");
        assert_eq!(m.stack(), [Value::Int(1)]);
    }

    /// A host that records what command 1 (`PrintString`'s place in these tests) is given, and
    /// answers command 2 with an int and command 3 by keeping the saved action.
    #[derive(Default)]
    struct Recorder {
        printed: Vec<String>,
        saved: Vec<SavedState>,
    }

    impl Host for Recorder {
        fn call(&mut self, machine: &mut Machine, command: u16, args: u8) -> Result<(), String> {
            match (command, args) {
                (1, 1) => {
                    let v = machine.pop()?;
                    self.printed.push(match v {
                        Value::Int(i) => i.to_string(),
                        Value::Float(f) => f.to_string(),
                        Value::String(s) => s.to_string(),
                        other => format!("{other:?}"),
                    });
                }
                (2, 0) => machine.push(Value::Int(42)),
                (3, 0) => self.saved.push(machine.stack_pop_command()?),
                _ => return Err(format!("no command {command} with {args}")),
            }
            Ok(())
        }
    }

    /// A host whose command 4 runs the same script again, inside the one calling it.
    struct Recursive {
        script: Arc<Script>,
        depth: u32,
        refused: Option<Error>,
    }

    impl Host for Recursive {
        fn call(&mut self, _: &mut Machine, _: u16, _: u8) -> Result<(), String> {
            self.depth += 1;
            let script = self.script.clone();
            if let Err(error) = Machine::default().run(&script, self) {
                self.refused.get_or_insert(error);
            }
            Ok(())
        }
    }

    #[test]
    fn the_eleventh_script_running_is_refused() {
        let script = Arc::new(Script::assemble(
            "again",
            vec![
                Op::Action {
                    command: PRINT_VECTOR,
                    args: 0,
                },
                Op::Retn,
            ],
        ));
        let mut host = Recursive {
            script: script.clone(),
            depth: 0,
            refused: None,
        };
        assert!(Machine::default().run(&script, &mut host).is_ok());
        // Ten running: the tenth's call asks for an eleventh, which is the only one refused.
        assert_eq!(host.depth, 10);
        assert_eq!(host.refused.as_ref().map(|e| e.script.as_str()), Some("again"));
        // And the count is back for the next run.
        assert_eq!(NESTED.get(), 0);
    }

    /// The frame `delayed` saves: a local 5, resumed at the instruction that prints it.
    fn delayed_five() -> SavedState {
        let script = Arc::new(Script::assemble(
            "delayed",
            vec![
                Op::Const(Value::Int(5)),
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 4,
                },
                Op::Jmp(21),
                Op::CpTopSp { offset: -4, size: 4 },
                Op::Action {
                    command: PRINT_FLOAT,
                    args: 1,
                },
                Op::Retn,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::MovSp(-4),
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        Machine::default().run(&script, &mut host).unwrap();
        host.saved.pop().unwrap()
    }

    /// A host whose command runs its script again, one inside another, until `running` scripts are running; then it
    /// resumes `saved` there, keeping what came of it and how many were running after.
    struct ResumeAt {
        nester: Arc<Script>,
        wanted: u32,
        running: u32,
        saved: Option<SavedState>,
        resumed: Recorder,
        result: Option<Result<(), Error>>,
        running_after: u32,
    }

    impl ResumeAt {
        fn new(wanted: u32) -> Self {
            Self {
                nester: Arc::new(Script::assemble(
                    "nester",
                    vec![
                        Op::Action {
                            command: PRINT_VECTOR,
                            args: 0,
                        },
                        Op::Retn,
                    ],
                )),
                wanted,
                running: 0,
                saved: Some(delayed_five()),
                resumed: Recorder::default(),
                result: None,
                running_after: 0,
            }
        }

        fn go(mut self) -> Self {
            let nester = self.nester.clone();
            self.running = 1;
            Machine::default().run(&nester, &mut self).unwrap();
            self
        }
    }

    impl Host for ResumeAt {
        fn call(&mut self, _: &mut Machine, _: u16, _: u8) -> Result<(), String> {
            if self.running < self.wanted {
                self.running += 1;
                let nester = self.nester.clone();
                Machine::default().run(&nester, self).map_err(|e| e.what)?;
                self.running -= 1;
            } else if let Some(saved) = self.saved.take() {
                self.result = Some(Machine::default().resume(saved, &mut self.resumed));
                self.running_after = NESTED.get();
            }
            Ok(())
        }
    }

    /// PushScript (0x00A2DE20): with nine running the state is taken, the tenth (the count's `JL 0xA`, 0x00A2DF82).
    #[test]
    fn push_script_takes_a_state_while_nine_scripts_run() {
        let at = ResumeAt::new(MAX_NESTED - 1).go();
        assert!(at.result.unwrap().is_ok());
        assert_eq!(at.resumed.printed, ["5"]);
        assert_eq!(at.running_after, MAX_NESTED - 1);
    }

    /// PushScript (0x00A2DE20): with ten running the state is refused (-0x279, 0x00A2DF8F), never run, and the count
    /// taken back to ten (0x00A2DF88..0x00A2DF8B).
    #[test]
    fn push_script_refuses_a_state_while_ten_scripts_run() {
        let at = ResumeAt::new(MAX_NESTED).go();
        let error = at.result.unwrap().unwrap_err();
        assert_eq!(error.script, "delayed");
        assert!(at.resumed.printed.is_empty(), "the refused state never runs");
        assert_eq!(at.running_after, MAX_NESTED);
    }

    /// PushScript (0x00A2DE20): the refused state's count is given back (0x00A2DF8B), so once the scripts have returned a
    /// state is taken again and nothing is left counted.
    #[test]
    fn push_script_gives_back_a_refused_count() {
        let _ = ResumeAt::new(MAX_NESTED).go();
        assert_eq!(NESTED.get(), 0);
        let mut host = Recorder::default();
        Machine::default().resume(delayed_five(), &mut host).unwrap();
        assert_eq!(host.printed, ["5"]);
        assert_eq!(NESTED.get(), 0);
    }

    fn run(ops: Vec<Op>) -> (Recorder, Result<(), Error>) {
        let script = Arc::new(Script::assemble("test", ops));
        let mut host = Recorder::default();
        let result = Machine::default().run(&script, &mut host);
        (host, result)
    }

    #[test]
    fn arithmetic_and_strings() {
        let (host, result) = run(vec![
            Op::Const(Value::Int(2)),
            Op::Const(Value::Int(3)),
            Op::Add(Pair::IntInt),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Const(Value::Float(1.5)),
            Op::Const(Value::Int(2)),
            Op::Mul(Pair::FloatInt),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Const(Value::String(Arc::from("Lyna"))),
            Op::Const(Value::String(Arc::from(" of Highever"))),
            Op::Add(Pair::StringString),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["5", "3", "Lyna of Highever"]);
    }

    #[test]
    fn a_resource_compared_with_a_string_by_its_text() {
        // gen00tr_talk: `if (rDialogOverride != NONE)`, a resource local against "NONE".
        let (host, result) = run(vec![
            Op::Const(Value::Resource(Arc::from("NONE"))),
            Op::Const(Value::String(Arc::from("NONE"))),
            Op::NotEqual(Pair::StringString),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Const(Value::Resource(Arc::from("bhm700_firstdoor.dlg"))),
            Op::Const(Value::String(Arc::from("NONE"))),
            Op::Equal(Pair::StringString),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["0", "0"]);
    }

    /// EQUAL and NEQUAL on a string or a resource cell (tags 5 and 0x60, tested at 0x00A30B93 and 0x00A30B98) call
    /// `ECBase::ECString::EqualsNoCase` 0x004C0A50 at 0x00A30BFE: the same length, then `WideEqualNoCase` 0x004C0350,
    /// which folds A to Z only. So a script's `==` on a tag or a resource name ignores ASCII case and nothing else.
    #[test]
    fn equal_on_strings_and_resources_ignores_ascii_case() {
        let print = Op::Action {
            command: PRINT_FLOAT,
            args: 1,
        };
        let text = |s: &str| Op::Const(Value::String(Arc::from(s)));
        let (host, result) = run(vec![
            text("GEN00FL_Alistair"),
            text("gen00fl_alistair"),
            Op::Equal(Pair::StringString),
            print.clone(),
            text("GEN00FL_Alistair"),
            text("gen00fl_alistair"),
            Op::NotEqual(Pair::StringString),
            print.clone(),
            Op::Const(Value::Resource(Arc::from("None"))),
            text("NONE"),
            Op::Equal(Pair::StringString),
            print.clone(),
            // A struct's string field is a string cell like any other: the loop tests each cell's own tag.
            Op::Const(Value::Int(1)),
            text("Door"),
            Op::Const(Value::Int(1)),
            text("door"),
            Op::Equal(Pair::Structs(8)),
            print.clone(),
            // Only A to Z fold (0x004C0350: a unit less 0x41 below 0x1A gets 0x20 added).
            text("\u{c9}t\u{e9}"),
            text("\u{e9}t\u{e9}"),
            Op::Equal(Pair::StringString),
            print.clone(),
            // The lengths are compared first (0x004C0A50).
            text("door"),
            text("doors"),
            Op::Equal(Pair::StringString),
            print.clone(),
            text("door"),
            text("moor"),
            Op::Equal(Pair::StringString),
            print,
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["1", "0", "1", "1", "0", "0", "0"]);
    }

    /// DIV and MOD by zero end the run with -644 (0x00A31BD8) and the script goes no further: an int divisor (`TEST
    /// ECX,ECX` at 0x00A313A2 for DIV, 0x00A316BA for MOD), a float divisor of two numbers (`FUCOM` against `FLDZ` at
    /// 0x00A3164E, `JNP 0x00A31BD6` at 0x00A31657), an int divisor made a float (0x00A31598), and the float a vector
    /// is divided by (0x00A31541). What the script did before the division stays done.
    #[test]
    fn division_or_modulo_by_zero_ends_the_run() {
        let print = Op::Action {
            command: PRINT_FLOAT,
            args: 1,
        };
        let int = |i| Op::Const(Value::Int(i));
        let float = |f| Op::Const(Value::Float(f));
        let vector = [1.0, 2.0, 3.0].map(float);
        let cases: Vec<(&str, Vec<Op>)> = vec![
            ("int / 0", vec![int(7), int(0), Op::Div(Pair::IntInt)]),
            ("int % 0", vec![int(7), int(0), Op::Mod]),
            ("float / 0.0", vec![float(7.0), float(0.0), Op::Div(Pair::FloatFloat)]),
            ("float / -0.0", vec![float(7.0), float(-0.0), Op::Div(Pair::FloatFloat)]),
            ("float / int 0", vec![float(7.0), int(0), Op::Div(Pair::FloatInt)]),
            ("int / 0.0", vec![int(7), float(0.0), Op::Div(Pair::IntFloat)]),
            (
                "vector / 0.0",
                [&vector[..], &[float(0.0), Op::Div(Pair::VectorFloat)][..]].concat(),
            ),
            (
                "0.0 and a vector",
                [&[float(0.0)][..], &vector[..], &[Op::Div(Pair::FloatVector)][..]].concat(),
            ),
        ];
        for (case, ops) in cases {
            let mut script = vec![int(1), print.clone()];
            script.extend(ops);
            script.extend([int(2), print.clone(), Op::Retn]);
            let (host, result) = run(script);
            let error = result.expect_err(case);
            assert!(error.what.contains(DIVISION_BY_ZERO), "{case}: {error}");
            assert_eq!(host.printed, ["1"], "{case}: the script stops at the division");
        }
    }

    /// A NaN divisor is not zero to DIV's test (`FUCOM` leaves C3, C2 and C0 set, `TEST AH,0x44` is then even and `JNP
    /// 0x00A31BD6` at 0x00A31657 is not taken): the division is made and the run goes on. A divisor that is not zero
    /// divides: the vector by the float whichever of the two is on top (0x00A31488).
    #[test]
    fn division_by_a_nan_or_a_nonzero_float_goes_on() {
        let float = |f| Op::Const(Value::Float(f));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                float(7.0),
                float(f32::NAN),
                Op::Div(Pair::FloatFloat),
                float(2.0),
                float(4.0),
                float(6.0),
                float(2.0),
                Op::Div(Pair::VectorFloat),
                float(4.0),
                float(2.0),
                float(4.0),
                float(6.0),
                Op::Div(Pair::FloatVector),
                Op::AbortScript,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Recorder::default()).unwrap();
        let floats: Vec<f32> = machine.stack().iter().map(|v| v.float().unwrap()).collect();
        assert!(floats[0].is_nan(), "7 / NaN is made, not refused");
        assert_eq!(floats[1..], [1.0, 2.0, 3.0, 0.5, 1.0, 1.5]);
    }

    /// A host whose every command runs `inner` in a machine of its own, nested in the run that called it, and goes on
    /// whatever came of it (as HandleEvent does, 0x006586D0).
    struct Nester {
        inner: Arc<Script>,
        finished: u32,
        failed: Vec<Error>,
    }

    impl Nester {
        fn new(inner: Script) -> Self {
            Self {
                inner: Arc::new(inner),
                finished: 0,
                failed: Vec::new(),
            }
        }
    }

    impl Host for Nester {
        fn call(&mut self, _: &mut Machine, _: u16, _: u8) -> Result<(), String> {
            let inner = self.inner.clone();
            match Machine::default().run(&inner, self) {
                Ok(()) => self.finished += 1,
                Err(error) => self.failed.push(error),
            }
            Ok(())
        }
    }

    /// The instruction limit is one count for the outermost run and everything it nests (the machine's +0x60, added to
    /// and tested at 0x00A3029B, zeroed by `RunScript` 0x00A31E70 only at nesting level -1, 0x00A31EDB): a script that
    /// hands on to another again and again is stopped once the two together have counted 0x20000, though neither
    /// alone comes near it. The nested run that reaches the limit fails, and the run that started it fails at its
    /// next instruction. The next outermost run begins a new count.
    #[test]
    fn the_instruction_limit_counts_the_outermost_run_and_every_run_nested_in_it() {
        /// Fixture: the nested script's instructions, its RETN among them.
        const INNER: u64 = 1001;
        /// The outer loop's own instructions each time round: the ACTION and the JMP back.
        const OUTER: u64 = 2;
        let inner = [vec![Op::Nop; INNER as usize - 1], vec![Op::Retn]].concat();
        let action = Op::Action {
            command: PRINT_VECTOR,
            args: 0,
        };
        let back = -(action.encoded_size() as i32);
        let outer = Arc::new(Script::assemble("outer", vec![action, Op::Jmp(back)]));
        // The limit is reached inside the nested run of the round after the last whole one.
        let whole_rounds = (BUDGET - 1) / (INNER + OUTER);
        for _ in 0..2 {
            let mut host = Nester::new(Script::assemble("inner", inner.clone()));
            let error = Machine::default().run(&outer, &mut host).unwrap_err();
            assert!(error.what.contains("(-632)"), "{error}");
            assert_eq!(error.script, "outer");
            assert_eq!(u64::from(host.finished), whole_rounds);
            assert_eq!(host.failed.len(), 1, "the nested run that reached the limit");
            assert!(host.failed[0].what.contains("(-632)"), "{}", host.failed[0]);
        }
    }

    /// The count is added to before an instruction and the run fails when it has reached the limit (`JGE 0x00A31B95`
    /// at 0x00A302A6): a run of as many instructions as the limit fails at its last, one of fewer ends.
    #[test]
    fn the_instruction_that_brings_the_count_to_the_limit_is_not_run() {
        let run_of = |instructions: usize| {
            let ops = [vec![Op::Nop; instructions - 1], vec![Op::Retn]].concat();
            let mut machine = Machine {
                budget: 5,
                ..Machine::default()
            };
            machine.run(&Arc::new(Script::assemble("counted", ops)), &mut Recorder::default())
        };
        assert!(run_of(4).is_ok());
        assert!(run_of(5).unwrap_err().what.contains("(-632)"));
    }

    /// A script of `depth` calls one inside another, `body` run in the innermost: each JSR jumps over the RETN its
    /// call returns to.
    fn calls_deep(name: &str, depth: usize, body: Vec<Op>) -> Script {
        let over = (Op::Jsr(0).encoded_size() + Op::Retn.encoded_size()) as i32;
        let mut ops = Vec::new();
        for _ in 0..depth {
            ops.extend([Op::Jsr(over), Op::Retn]);
        }
        ops.extend(body);
        ops.push(Op::Retn);
        Script::assemble(name, ops)
    }

    /// The return stack holds 0x80 addresses, the -1 that ends the run among them, and the JSR whose push brings the
    /// depth to 0x80 ends the run with -638 (`PushBasePointer` 0x00A2D180, `CMP ECX,0x80` at 0x00A2D1A0; `JZ
    /// 0x00A31BBA` at 0x00A30A75): 126 calls one inside another run, the 127th fails.
    #[test]
    fn the_return_stack_takes_fewer_than_0x80_addresses() {
        let run_of =
            |depth| Machine::default().run(&Arc::new(calls_deep("deep", depth, vec![])), &mut Recorder::default());
        assert!(run_of(RETURNS_MAX - 2).is_ok());
        let error = run_of(RETURNS_MAX - 1).unwrap_err();
        assert!(error.what.contains("(-638)"), "{error}");
    }

    /// The return stack is one for every script running (the machine's +0x1750, zeroed by `RunScript` 0x00A31E70 only
    /// at nesting level -1, 0x00A31EDE): a nested run begins at the depth of the run that started it. Its failure puts
    /// the depth back where it began (0x00A31E12) and the outer script returns from all its calls.
    #[test]
    fn a_nested_run_shares_the_return_stack_of_the_run_that_started_it() {
        /// Fixture: the outer script's calls when it starts the nested run.
        const OUTER_CALLS: usize = 100;
        // Held when the nested script makes its first call: the outer run's -1 and calls, and the nested run's -1.
        let held = 1 + OUTER_CALLS + 1;
        let action = Op::Action {
            command: PRINT_VECTOR,
            args: 0,
        };
        let outer = Arc::new(calls_deep("outer", OUTER_CALLS, vec![action]));
        let fits = RETURNS_MAX - 1 - held;
        let mut host = Nester::new(calls_deep("inner", fits, vec![]));
        Machine::default().run(&outer, &mut host).unwrap();
        assert_eq!((host.finished, host.failed.len()), (1, 0));
        let mut host = Nester::new(calls_deep("inner", fits + 1, vec![]));
        Machine::default().run(&outer, &mut host).unwrap();
        assert_eq!(host.finished, 0);
        assert!(host.failed[0].what.contains("(-638)"), "{}", host.failed[0]);
    }

    /// An array is one lock however many cells name it: comparing an array's cell with a copy of itself, and storing
    /// an array into itself, each meet the same array on both sides. The script's comparison never compares two
    /// arrays: EQUAL has no case for an array's tag and ends the run with -648 (`JA 0x00A31BCF` at 0x00A30BAA) when
    /// it reaches such a cell, and does not reach it when a cell above already differs (0x00A30B18). The array store
    /// takes only a value of the array's element type (0x00A2ECA8), which an array never is, so the store of an array
    /// into itself stores nothing and the run goes on.
    #[test]
    fn an_array_met_twice_is_compared_and_stored_without_waiting_on_itself() {
        // A value's own equality (the tests' and the hosts'): the same array, an equal one, a different one.
        let a = Value::array(0x40, vec![Value::Int(1)]);
        let same = a.clone();
        assert!(a == same && a == Value::array(0x40, vec![Value::Int(1)]));
        assert!(a != Value::array(0x40, vec![Value::Int(2)]));
        // struct { int[] a; } against a copy of itself: the array's cell is reached.
        let (_, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)),
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Equal(Pair::Structs(4)),
            Op::Retn,
        ]);
        assert!(result.unwrap_err().what.contains("(-648)"));
        // struct { int[] a; int n; } with n differing: the top cells differ and the array's are not reached.
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)),
            Op::Const(Value::Int(1)),
            Op::CpTopSp { offset: -8, size: 4 },
            Op::Const(Value::Int(2)),
            Op::Equal(Pair::Structs(8)),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["0"]);
        // a[0] = a.
        let script = Arc::new(Script::assemble(
            "store",
            vec![
                Op::RsAdd(Kind::Array(0x40)),
                Op::CpTopSp { offset: -4, size: 4 },
                Op::Const(Value::Int(0)),
                Op::CpSpToAl { offset: -12, size: 4 },
                Op::AbortScript,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Recorder::default()).unwrap();
        assert_eq!(
            machine.stack(),
            [Value::array(0x40, vec![]), Value::array(0x40, vec![])]
        );
    }

    /// A saved state holds the arrays of the script it was cut from, not copies of them: `SaveStack` (0x00A2FB90)
    /// copies each cell with `CopyCellValue` (0x00A2D610), which for an array takes another reference to the same
    /// elements (0x00A2D260). An element the script stores after the state was taken is read by the state when it runs.
    #[test]
    fn a_saved_state_holds_the_same_array_as_the_script_it_was_cut_from() {
        let script = Arc::new(Script::assemble(
            "delayed",
            vec![
                Op::RsAdd(Kind::Array(0x40)), // int[] a
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 4,
                },
                Op::Jmp(27),
                // The state, when it runs: prints a[0].
                Op::Const(Value::Int(0)),
                Op::CpAlToPSp { offset: -8, size: 4 },
                Op::Action {
                    command: PRINT_FLOAT,
                    args: 1,
                },
                Op::Retn,
                // The script: the state is taken, then a[0] = 7.
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::Const(Value::Int(7)),
                Op::Const(Value::Int(0)),
                Op::CpSpToAl { offset: -12, size: 4 },
                Op::MovSp(-8),
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        Machine::default().run(&script, &mut host).unwrap();
        let saved = host.saved.pop().unwrap();
        Machine::default().resume(saved, &mut host).unwrap();
        assert_eq!(host.printed, ["7"]);
    }

    /// A string compared with a resource is compared by their texts, without case, whichever of the two is the
    /// resource. EQUAL and NEQUAL take the operand types 0x20 to 0x24 and 0x30 to 0x39 (0x00A30A85 to 0x00A30AA4): there
    /// is no mixed pair, the compiler emits the string pair 0x23 and the loop goes by the top cell's tag, sending a
    /// string's 5 and a resource's 0x60 alike (0x00A30B93, 0x00A30B98) to `EqualsNoCase` 0x004C0A50 with both cells'
    /// texts (0x00A30BFE). gen00tr_talk, in the mage origin, tests its resource local so: `rDialogOverride != NONE`.
    #[test]
    fn a_string_and_a_resource_are_compared_by_their_texts_without_case() {
        let print = Op::Action {
            command: PRINT_FLOAT,
            args: 1,
        };
        let string = |s: &str| Op::Const(Value::String(Arc::from(s)));
        let resource = |s: &str| Op::Const(Value::Resource(Arc::from(s)));
        let (host, result) = run(vec![
            // An override left at none, in another case than the constant's: `!=` is FALSE.
            resource("none"),
            string("NONE"),
            Op::NotEqual(Pair::StringString),
            print.clone(),
            // An override set: `!=` is TRUE.
            resource("bhm700_firstdoor.dlg"),
            string("NONE"),
            Op::NotEqual(Pair::StringString),
            print.clone(),
            // The resource on top, the string under it.
            string("None"),
            resource("NONE"),
            Op::Equal(Pair::StringString),
            print.clone(),
            // Two resources.
            resource("BHM700_FirstDoor.dlg"),
            resource("bhm700_firstdoor.dlg"),
            Op::Equal(Pair::StringString),
            print,
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["0", "1", "1", "1"]);
    }

    #[test]
    fn a_subroutine_with_its_result() {
        // main: reserve the result, call the function, print it. The function puts 42 in the
        // caller's cell, as the compiler's CPDOWNSP does.
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Int),
            Op::Jsr(13),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
            Op::Action {
                command: PRINT_STRING,
                args: 0,
            },
            Op::CpDownSp { offset: -8, size: 4 },
            Op::MovSp(-4),
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["42"]);
    }

    #[test]
    fn branches_and_loops() {
        // for (i = 3; i; i--) print(i)
        let (host, result) = run(vec![
            Op::Const(Value::Int(3)),
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Jz(31),
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::DecISp(-4),
            Op::Jmp(-33),
            Op::MovSp(-4),
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["3", "2", "1"]);
    }

    #[test]
    fn globals_by_the_base_pointer() {
        // A global set to 7, the frame saved, a function reading it through the base pointer: BP is the stack's
        // size before SAVEBP pushed the old one (0x00a30f5a), so the last global is at -4, as the compiler gives it
        // (den600pt_bigfight's `CPTOPBP -4` at 0x0f97, its resource global).
        let (host, result) = run(vec![
            Op::Const(Value::Int(7)),
            Op::SaveBp,
            Op::CpTopBp { offset: -4, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::IncIBp(-4),
            Op::CpTopBp { offset: -4, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::RestoreBp,
            Op::MovSp(-4),
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["7", "8"]);
    }

    #[test]
    fn a_delayed_action_runs_later_in_its_frame() {
        // A local 5; STORE_STATE saves it with the code after the jump; the command keeps the
        // action; the action prints the local when resumed.
        let script = Arc::new(Script::assemble(
            "delayed",
            vec![
                Op::Const(Value::Int(5)),
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 4,
                },
                Op::Jmp(21),
                Op::CpTopSp { offset: -4, size: 4 },
                Op::Action {
                    command: PRINT_FLOAT,
                    args: 1,
                },
                Op::Retn,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::MovSp(-4),
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        let mut machine = Machine::default();
        machine.run(&script, &mut host).unwrap();
        assert!(host.printed.is_empty());
        let saved = host.saved.pop().unwrap();
        machine.resume(saved, &mut host).unwrap();
        assert_eq!(host.printed, ["5"]);
    }

    #[test]
    fn a_delayed_action_keeps_the_globals_below_the_base_pointer() {
        // A global 9 and the frame saved; STORE_STATE keeps one global's cell. The engine's copy (0x00a2fb90, called by
        // StackPopCommand 0x00a2fd10 with STORE_STATE's two sizes) takes the globals from below BP, which SAVEBP set to
        // the stack's size before its push (0x00a30f5a): the global, not the saved BP. Resumed, `CPTOPBP -4` reads it.
        let script = Arc::new(Script::assemble(
            "delayed_global",
            vec![
                Op::Const(Value::Int(9)),
                Op::SaveBp,
                Op::StoreState {
                    resume: 0x10,
                    bp: 4,
                    sp: 0,
                },
                Op::Jmp(21),
                Op::CpTopBp { offset: -4, size: 4 },
                Op::Action {
                    command: PRINT_FLOAT,
                    args: 1,
                },
                Op::Retn,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::RestoreBp,
                Op::MovSp(-4),
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        let mut machine = Machine::default();
        machine.run(&script, &mut host).unwrap();
        assert!(host.printed.is_empty());
        let saved = host.saved.pop().unwrap();
        assert_eq!(saved.globals, [Value::Int(9)]);
        machine.resume(saved, &mut host).unwrap();
        assert_eq!(host.printed, ["9"]);
    }

    /// The frame `STORE_STATE` saves (`SaveStack` 0x00A2FB90) after `setup`, with `resumed` as the action's code, and
    /// the machine and host it was saved with.
    fn saved_frame(setup: Vec<Op>, bp: i32, sp: i32, resumed: Vec<Op>) -> (Machine, Recorder, SavedState) {
        popped(setup, bp, sp, resumed, vec![])
    }

    /// As [`saved_frame`], with `between` run after the `STORE_STATE` and before the command pops the frame
    /// (`StackPopCommand` 0x00A2FD10).
    fn popped(setup: Vec<Op>, bp: i32, sp: i32, resumed: Vec<Op>, between: Vec<Op>) -> (Machine, Recorder, SavedState) {
        let skip: u32 = resumed.iter().map(Op::encoded_size).sum();
        let mut ops = setup;
        ops.push(Op::StoreState { resume: 0x10, bp, sp });
        ops.push(Op::Jmp(6 + skip as i32 + 2));
        ops.extend(resumed);
        ops.push(Op::Retn);
        ops.extend(between);
        ops.push(Op::Action {
            command: PRINT_OBJECT,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("stored", ops));
        let mut host = Recorder::default();
        // Room for a stack past SAVED_CELLS_MAX on both sides of BP, one CONST a cell.
        let mut machine = Machine {
            budget: u64::MAX,
            ..Machine::default()
        };
        machine.run(&script, &mut host).unwrap();
        let saved = host.saved.pop().unwrap();
        (machine, host, saved)
    }

    fn ints(values: &[i32]) -> Vec<Value> {
        values.iter().map(|&v| Value::Int(v)).collect()
    }

    /// Two globals under a SAVEBP, a local above it: the stack is 1, 2, the saved BP 0, 3, and BP is 2.
    fn two_globals_one_local() -> Vec<Op> {
        vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::SaveBp,
            Op::Const(Value::Int(3)),
        ]
    }

    #[test]
    fn save_stack_0x00a2fb90_keeps_the_globals_below_the_base_pointer_in_order() {
        let (_, _, saved) = saved_frame(two_globals_one_local(), 8, 0, vec![]);
        assert_eq!(saved.globals, ints(&[1, 2]));
        assert!(saved.locals.is_empty());
    }

    #[test]
    fn save_stack_0x00a2fb90_keeps_the_top_cells_as_the_locals_in_order() {
        let ops = vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::Const(Value::Int(3)),
        ];
        let (_, _, saved) = saved_frame(ops, 0, 8, vec![]);
        assert!(saved.globals.is_empty());
        assert_eq!(saved.locals, ints(&[2, 3]));
    }

    #[test]
    fn save_stack_0x00a2fb90_resumes_with_the_globals_under_the_base_pointer_and_the_locals_on_top() {
        let print = || Op::Action {
            command: PRINT_FLOAT,
            args: 1,
        };
        let resumed = vec![
            Op::CpTopBp { offset: -4, size: 4 },
            print(),
            Op::CpTopSp { offset: -4, size: 4 },
            print(),
        ];
        let (mut machine, mut host, saved) = saved_frame(two_globals_one_local(), 4, 4, resumed);
        assert_eq!(saved.globals, ints(&[2]));
        assert_eq!(saved.locals, ints(&[3]));
        machine.resume(saved, &mut host).unwrap();
        assert_eq!(host.printed, ["2", "3"]);
    }

    #[test]
    fn save_stack_0x00a2fb90_with_both_sizes_zero_keeps_the_whole_stack() {
        let (_, _, saved) = saved_frame(two_globals_one_local(), 0, 0, vec![]);
        assert_eq!(saved.globals, ints(&[1, 2]));
        assert_eq!(
            saved.locals,
            ints(&[0, 3]),
            "the saved BP and the local, everything from BP up"
        );
    }

    #[test]
    fn save_stack_0x00a2fb90_cuts_the_globals_to_those_below_the_base_pointer() {
        let (_, _, saved) = saved_frame(two_globals_one_local(), 16, 0, vec![]);
        assert_eq!(saved.globals, ints(&[1, 2]));
    }

    #[test]
    fn save_stack_0x00a2fb90_keeps_nothing_for_a_negative_size() {
        let (_, _, saved) = saved_frame(two_globals_one_local(), -4, 4, vec![]);
        assert!(saved.globals.is_empty());
        assert_eq!(saved.locals, ints(&[3]));
        let (_, _, saved) = saved_frame(two_globals_one_local(), 4, -4, vec![]);
        assert_eq!(saved.globals, ints(&[2]));
        assert!(saved.locals.is_empty());
    }

    #[test]
    fn save_stack_0x00a2fb90_keeps_at_most_saved_cells_max_of_each() {
        let cells = SAVED_CELLS_MAX + 1;
        let mut ops: Vec<Op> = (0..cells).map(|i| Op::Const(Value::Int(i))).collect();
        ops.push(Op::SaveBp);
        ops.extend((0..cells).map(|i| Op::Const(Value::Int(-i))));
        let (_, _, saved) = saved_frame(ops, cells * 4, cells * 4, vec![]);
        assert_eq!(saved.globals.len(), SAVED_CELLS_MAX as usize);
        assert_eq!(saved.globals[0], Value::Int(1), "the cells nearest BP");
        assert_eq!(saved.locals.len(), SAVED_CELLS_MAX as usize);
        assert_eq!(saved.locals[0], Value::Int(-1), "the top cells");
    }

    #[test]
    fn save_stack_0x00a2fb90_counts_a_size_in_whole_cells_rounding_down() {
        let (_, _, saved) = saved_frame(two_globals_one_local(), 7, 7, vec![]);
        assert_eq!(saved.globals, ints(&[2]));
        assert_eq!(saved.locals, ints(&[3]));
    }

    #[test]
    fn save_stack_0x00a2fb90_shifts_a_size_so_minus_one_byte_is_a_negative_count_not_zero() {
        // SAR 2 (0x00A2FBA9) makes -1 of -1, where a division would make 0 and both sizes 0 keep the whole stack.
        let (_, _, saved) = saved_frame(two_globals_one_local(), -1, -1, vec![]);
        assert!(saved.globals.is_empty());
        assert!(saved.locals.is_empty());
    }

    #[test]
    fn save_stack_0x00a2fb90_copies_the_cells_and_leaves_the_stack_it_took_them_from() {
        // A local 5 saved by the command, then raised to 6 by the script that goes on.
        let script = Arc::new(Script::assemble(
            "copied",
            vec![
                Op::Const(Value::Int(5)),
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 4,
                },
                Op::Jmp(8),
                Op::Retn,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::IncISp(-4),
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        let mut machine = Machine::default();
        machine.run(&script, &mut host).unwrap();
        let saved = host.saved.pop().unwrap();
        assert_eq!(
            machine.stack(),
            ints(&[6]),
            "the stack keeps its cell, and goes on changing it"
        );
        assert_eq!(saved.locals, ints(&[5]), "the saved cell is its own");
    }

    #[test]
    fn stack_pop_command_0x00a2fd10_copies_the_cells_as_the_command_pops_them() {
        let setup = vec![Op::Const(Value::Int(5))];
        let (_, _, saved) = popped(setup, 0, 4, vec![], vec![Op::IncISp(-4)]);
        assert_eq!(
            saved.locals,
            ints(&[6]),
            "the cell as the command found it, not as STORE_STATE did"
        );
    }

    #[test]
    fn stack_pop_command_0x00a2fd10_takes_the_last_store_states_sizes() {
        let setup = vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            // An earlier STORE_STATE, resuming at the next instruction, whose sizes the later one replaces.
            Op::StoreState {
                resume: 10,
                bp: 0,
                sp: 8,
            },
        ];
        let (_, _, saved) = saved_frame(setup, 0, 4, vec![]);
        assert_eq!(saved.locals, ints(&[2]));
    }

    #[test]
    fn stack_pop_command_0x00a2fd10_resumes_at_the_code_store_state_marked() {
        let setup = vec![
            Op::Const(Value::Int(1)),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
        ];
        let resumed = vec![
            Op::Const(Value::Int(7)),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
        ];
        let (mut machine, mut host, saved) = saved_frame(setup, 0, 0, resumed);
        assert_eq!(host.printed, ["1"], "the action's code is jumped over in the run");
        machine.resume(saved, &mut host).unwrap();
        assert_eq!(host.printed, ["1", "7"], "only the action's code runs on resume");
    }

    #[test]
    fn stack_pop_command_0x00a2fd10_keeps_the_script_it_was_taken_in() {
        let (_, _, saved) = saved_frame(vec![], 0, 0, vec![]);
        assert_eq!(saved.script.name, "stored");
    }

    #[test]
    fn stack_pop_command_0x00a2fd10_keeps_the_calls_so_the_action_returns_into_its_caller() {
        // main: JSR F, then prints 1. F: STORE_STATE, the action (prints 2), the command taking it.
        let print = || Op::Action {
            command: PRINT_FLOAT,
            args: 1,
        };
        let script = Arc::new(Script::assemble(
            "calls",
            vec![
                Op::Jsr(19),
                Op::Const(Value::Int(1)),
                print(),
                Op::Retn,
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 0,
                },
                Op::Jmp(19),
                Op::Const(Value::Int(2)),
                print(),
                Op::Retn,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        let mut machine = Machine::default();
        machine.run(&script, &mut host).unwrap();
        assert_eq!(host.printed, ["1"]);
        let saved = host.saved.pop().unwrap();
        machine.resume(saved, &mut host).unwrap();
        assert_eq!(
            host.printed,
            ["1", "2", "1"],
            "the action's RETN goes back into main after the JSR"
        );
    }

    /// A host keeping what WAITFOR hands it.
    #[derive(Default)]
    struct Waiter {
        waits: Vec<(f32, SavedState)>,
    }

    impl Host for Waiter {
        fn call(&mut self, _: &mut Machine, command: u16, _: u8) -> Result<(), String> {
            Err(format!("no command {command}"))
        }

        fn wait_for(&mut self, seconds: f32, state: SavedState) -> Result<(), String> {
            self.waits.push((seconds, state));
            Ok(())
        }
    }

    #[test]
    fn stack_pop_command_0x00a2fd10_hands_waitfor_its_frame_and_the_run_keeps_no_stack() {
        let script = Arc::new(Script::assemble(
            "wait",
            vec![
                Op::Const(Value::Int(5)),
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 4,
                },
                Op::Jmp(8),
                Op::Retn,
                Op::Const(Value::Float(1.5)),
                Op::WaitFor,
                Op::Retn,
            ],
        ));
        let mut host = Waiter::default();
        let mut machine = Machine::default();
        machine.run(&script, &mut host).unwrap();
        let (seconds, saved) = host.waits.pop().unwrap();
        assert_eq!(seconds, 1.5);
        assert_eq!(saved.locals, ints(&[5]), "the seconds popped before the frame is made");
        assert!(machine.stack().is_empty());
    }

    /// `ClientAIMaster::DiscardDelayedPayload` (0x00649990): a dropped delayed event of kind 1 with a payload has it
    /// freed as a script frame (`CVirtualMachine::DeleteScript` 0x00A30190: the situation destroyed, 0x00A3019B, and its
    /// memory freed, 0x00A301A1). The frame is never run and holds nothing after it: here its script goes back to its one
    /// owner and nothing is printed.
    #[test]
    fn a_discarded_delayed_frame_is_freed_and_never_runs_0x00649990() {
        let script = Arc::new(Script::assemble(
            "discarded",
            vec![
                Op::Const(Value::Int(5)),
                Op::StoreState {
                    resume: 0x10,
                    bp: 0,
                    sp: 4,
                },
                Op::Jmp(21),
                Op::CpTopSp { offset: -4, size: 4 },
                Op::Action {
                    command: PRINT_FLOAT,
                    args: 1,
                },
                Op::Retn,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 0,
                },
                Op::MovSp(-4),
                Op::Retn,
            ],
        ));
        let mut host = Recorder::default();
        Machine::default().run(&script, &mut host).unwrap();
        let saved = host.saved.pop().unwrap();
        assert_eq!(Arc::strong_count(&script), 2, "the frame holds the script");
        drop(saved);
        assert_eq!(Arc::strong_count(&script), 1, "the frame is freed");
        assert!(host.printed.is_empty(), "the frame never ran");
    }

    #[test]
    fn a_jump_lands_on_an_instruction() {
        // The JSR at 2 by 12 reaches 14, inside the ACTION from 10 to 15.
        let (_, result) = run(vec![
            Op::RsAdd(Kind::Int),
            Op::Jsr(12),
            Op::Nop,
            Op::Action {
                command: PRINT_STRING,
                args: 0,
            },
            Op::Retn,
        ]);
        let error = result.unwrap_err();
        assert!(error.what.contains("no instruction there"), "{error}");
    }

    #[test]
    fn arrays_by_element() {
        // int[] a; a[2] = 7; print(a[2]); print(a[0]): the gap the write leaves is filled with 0.
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)),
            Op::Const(Value::Int(7)),
            Op::Const(Value::Int(2)),
            Op::CpSpToAl { offset: -12, size: 4 },
            Op::MovSp(-4),
            Op::Const(Value::Int(2)),
            // The offset counts from the top with the index still pushed.
            Op::CpAlToPSp { offset: -8, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Const(Value::Int(0)),
            Op::CpAlToPSp { offset: -8, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["7", "0"]);
    }

    /// `WriteArrayElement` (0x00A2EC20): a value of another type than the array's element is not stored, and the store
    /// still succeeds (0x00A2ECA8 jumps to the return of 1, 0x00A2EE30): the element keeps what it had.
    #[test]
    fn write_array_element_drops_a_value_of_another_type() {
        // int[] a; a[0] = 7; a[0] = 1.5; print(a[0]): the float is not stored.
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)),
            Op::Const(Value::Int(7)),
            Op::Const(Value::Int(0)),
            Op::CpSpToAl { offset: -12, size: 4 },
            Op::MovSp(-4),
            Op::Const(Value::Float(1.5)),
            Op::Const(Value::Int(0)),
            Op::CpSpToAl { offset: -12, size: 4 },
            Op::MovSp(-4),
            Op::Const(Value::Int(0)),
            Op::CpAlToPSp { offset: -8, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["7"]);
    }

    /// An array a script copies is the same array: the copy of a cell that holds one (`CVirtualMachineStack::CopyValue`
    /// 0x00A2D4E0) takes another reference to the same elements (`ScriptArray::ScriptArray_copy` 0x00A2D260, the count
    /// at the `ScriptArrayRef`'s +4 raised), and the array store writes into them (`WriteArrayElement` 0x00A2EC20). So
    /// after `int[] b = a; b[0] = 7;` the script reads 7 from `a[0]`. No command changes an array it is passed (the
    /// three that pop one, 0x0066D230, 0x00670EB0 and 0x00673280, read it or filter a copy of its vector): the store
    /// instruction is the one way a script changes an array in place.
    #[test]
    fn an_array_copied_is_the_same_array() {
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)),        // int[] a
            Op::CpTopSp { offset: -4, size: 4 }, // int[] b = a
            Op::Const(Value::Int(7)),
            Op::Const(Value::Int(0)),
            Op::CpSpToAl { offset: -12, size: 4 }, // b[0] = 7
            Op::MovSp(-4),
            Op::Const(Value::Int(0)),
            Op::CpAlToPSp { offset: -12, size: 4 }, // a[0]
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["7"]);
    }

    /// Two arrays a script declares are two arrays (`StackPushNewArray` 0x00A2F140 makes each its own elements,
    /// `ScriptArray::ScriptArray` 0x00A2E920): a store into one leaves the other as it was.
    #[test]
    fn two_arrays_declared_share_nothing() {
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)), // int[] a
            Op::RsAdd(Kind::Array(0x40)), // int[] b
            Op::Const(Value::Int(7)),
            Op::Const(Value::Int(0)),
            Op::CpSpToAl { offset: -12, size: 4 }, // b[0] = 7
            Op::MovSp(-4),
            Op::Const(Value::Int(0)),
            Op::CpAlToPSp { offset: -12, size: 4 }, // a[0], past the end of an empty array: 0
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["0"]);
    }

    /// An array of `tag` reserved, each `(value, index)` stored into it in turn; the array's elements as the run left them.
    fn stored(tag: u8, writes: &[(Value, i32)]) -> Result<Vec<Value>, Error> {
        let mut ops = vec![Op::RsAdd(Kind::Array(tag))];
        for (value, index) in writes {
            ops.extend([
                Op::Const(value.clone()),
                Op::Const(Value::Int(*index)),
                Op::CpSpToAl { offset: -12, size: 4 },
                Op::MovSp(-4),
            ]);
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("store", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Recorder::default())?;
        match machine.stack() {
            [Value::Array(t, elements)] if *t == tag => Ok(elements.to_vec()),
            other => panic!("the array, not {other:?}"),
        }
    }

    /// WriteArrayElement (0x00A2EC20): an element index above 0x400 answers 0 (0x00A2EC80 to 0x00A2EF47) and the run
    /// fails; a negative one is the same, taken unsigned.
    #[test]
    fn write_array_element_fails_an_index_above_0x400() {
        assert!(stored(0x40, &[(Value::Int(7), ARRAY_INDEX_MAX + 1)]).is_err());
        assert!(stored(0x40, &[(Value::Int(7), -1)]).is_err());
    }

    /// WriteArrayElement (0x00A2EC20): 0x400 itself passes the `JA` at 0x00A2EC80, the array grown to 0x401.
    #[test]
    fn write_array_element_stores_at_index_0x400() {
        let elements = stored(0x40, &[(Value::Int(7), ARRAY_INDEX_MAX)]).unwrap();
        assert_eq!(elements.len(), ARRAY_INDEX_MAX as usize + 1);
        assert_eq!(elements[ARRAY_INDEX_MAX as usize], Value::Int(7));
    }

    /// WriteArrayElement (0x00A2EC20): a value of the element type replaces what the element held, for each of the int,
    /// float, string, object and resource arrays (0x00A2ED07, 0x00A2ED49, 0x00A2EE2E, 0x00A2ED8B, 0x00A2EEE9).
    #[test]
    fn write_array_element_replaces_the_element() {
        let cases = [
            (0x40, Value::Int(1), Value::Int(2)),
            (0x41, Value::Float(1.5), Value::Float(2.5)),
            (0x42, Value::String(Arc::from("a")), Value::String(Arc::from("b"))),
            (0x43, Value::Object(1), Value::Object(2)),
            (
                0x44,
                Value::Resource(Arc::from("a.dlg")),
                Value::Resource(Arc::from("b.dlg")),
            ),
        ];
        for (tag, first, second) in cases {
            let elements = stored(tag, &[(first, 0), (second.clone(), 0)]).unwrap();
            assert_eq!(elements, [second], "array {tag:#x}");
        }
    }

    /// WriteArrayElement (0x00A2EC20): a write past the end resizes to index + 1 with zeros (0x005AE960, 0x00534B10,
    /// 0x0063D330 = fill with 0): object id 0, not OBJECT_INVALID; a null string or resource, read as an empty one.
    #[test]
    fn write_array_element_fills_the_gap_with_zeros() {
        let cases = [
            (0x40, Value::Int(7), Value::Int(0)),
            (0x41, Value::Float(7.0), Value::Float(0.0)),
            (0x42, Value::String(Arc::from("s")), Value::String(Arc::from(""))),
            (0x43, Value::Object(7), Value::Object(0)),
            (0x44, Value::Resource(Arc::from("r")), Value::Resource(Arc::from(""))),
        ];
        for (tag, value, zero) in cases {
            let elements = stored(tag, &[(value.clone(), 2)]).unwrap();
            assert_eq!(elements, [zero.clone(), zero, value], "array {tag:#x}");
        }
    }

    /// WriteArrayElement (0x00A2EC20): a value whose type is not the element type (0x00A2ECA8) is not stored, nor does
    /// it grow the array, and the store answers 1 (0x00A2EE30).
    #[test]
    fn write_array_element_skips_a_value_of_another_type_and_succeeds() {
        let elements = stored(
            0x40,
            &[(Value::Int(7), 0), (Value::Float(1.5), 0), (Value::Object(3), 4)],
        )
        .unwrap();
        assert_eq!(elements, [Value::Int(7)]);
        let elements = stored(0x43, &[(Value::Int(3), 1)]).unwrap();
        assert!(elements.is_empty());
    }

    /// WriteArrayElement (0x00A2EC20): an element type outside the jump table's cases (0x00A2ECB5) stores nothing and
    /// still answers 1.
    #[test]
    fn write_array_element_stores_nothing_in_an_array_of_no_case() {
        let elements = stored(0x45, &[(Value::Int(7), 0)]).unwrap();
        assert!(elements.is_empty());
    }

    /// WriteArrayElement (0x00A2EC20): an engine-structure array (element type 0x10..0x19) takes its own structure
    /// (0x00A2EEEE..0x00A2EF40), the gap null handles; another structure type is not stored.
    #[test]
    fn write_array_element_stores_an_engine_structure() {
        use crate::scripting::value::Engine;
        let effect = Value::Engine(Engine { kind: 0x13, id: 5 });
        let elements = stored(0x53, &[(effect.clone(), 1)]).unwrap();
        assert_eq!(elements, [Value::Engine(Engine { kind: 0x13, id: 0 }), effect]);
        let event = Value::Engine(Engine { kind: 0x10, id: 5 });
        assert!(stored(0x53, &[(event, 0)]).unwrap().is_empty());
    }

    /// An array of `tag` given `writes` as `stored` does, then element `index` read: the array and the cell pushed.
    fn read(tag: u8, writes: &[(Value, i32)], index: i32) -> Result<(Vec<Value>, Value), Error> {
        let mut ops = vec![Op::RsAdd(Kind::Array(tag))];
        for (value, at) in writes {
            ops.extend([
                Op::Const(value.clone()),
                Op::Const(Value::Int(*at)),
                Op::CpSpToAl { offset: -12, size: 4 },
                Op::MovSp(-4),
            ]);
        }
        ops.extend([
            Op::Const(Value::Int(index)),
            Op::CpAlToPSp { offset: -8, size: 4 },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("read", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Recorder::default())?;
        match machine.stack() {
            [Value::Array(t, elements), cell] if *t == tag => Ok((elements.to_vec(), cell.clone())),
            other => panic!("the array and the cell read, not {other:?}"),
        }
    }

    /// ReadArrayElement (0x00A2F840): an index above 0x400 answers 0 (0x00A2F8D5 to 0x00A2FB04) and the run fails; a
    /// negative one is the same, taken unsigned.
    #[test]
    fn read_array_element_fails_an_index_above_0x400() {
        assert!(read(0x40, &[], ARRAY_INDEX_MAX + 1).is_err());
        assert!(read(0x40, &[(Value::Int(7), 0)], -1).is_err());
    }

    /// ReadArrayElement (0x00A2F840): 0x400 passes the `JA` at 0x00A2F8D5: the element there, or the zero past the end.
    #[test]
    fn read_array_element_reads_index_0x400() {
        let (_, cell) = read(0x40, &[(Value::Int(7), ARRAY_INDEX_MAX)], ARRAY_INDEX_MAX).unwrap();
        assert_eq!(cell, Value::Int(7));
        let (_, cell) = read(0x40, &[], ARRAY_INDEX_MAX).unwrap();
        assert_eq!(cell, Value::Int(0));
    }

    /// ReadArrayElement (0x00A2F840): an index inside the array pushes a copy of the element, of each element type
    /// (0x00A2F924, 0x00A2F94E, 0x00A2F9D7, 0x00A2F978, 0x00A2FA5A, 0x00A2FAF1), and leaves the array as it was.
    #[test]
    fn read_array_element_pushes_a_copy_of_the_element() {
        use crate::scripting::value::Engine;
        let cases = [
            (0x40, Value::Int(7)),
            (0x41, Value::Float(1.5)),
            (0x42, Value::String(Arc::from("s"))),
            (0x43, Value::Object(9)),
            (0x44, Value::Resource(Arc::from("r.dlg"))),
            (0x53, Value::Engine(Engine { kind: 0x13, id: 5 })),
        ];
        for (tag, value) in cases {
            let (elements, cell) = read(tag, &[(Value::clone(&value), 0)], 0).unwrap();
            assert_eq!(cell, value, "array {tag:#x}");
            assert_eq!(elements, [value], "array {tag:#x} unchanged");
        }
    }

    /// ReadArrayElement (0x00A2F840): past the end the cell keeps the zero SetCellType (0x00A2D090) gave it: 0, 0.0,
    /// OBJECT_INVALID (0x00A2D0EC), "" for a string or resource (0x00A2FA09, 0x00A2FA9C), a null structure (0x00A2FAFC).
    #[test]
    fn read_array_element_past_the_end_is_the_types_zero() {
        use crate::scripting::value::Engine;
        let cases = [
            (0x40, Value::Int(0)),
            (0x41, Value::Float(0.0)),
            (0x42, Value::String(Arc::from(""))),
            (0x43, Value::Object(OBJECT_INVALID)),
            (0x44, Value::Resource(Arc::from(""))),
            (0x53, Value::Engine(Engine { kind: 0x13, id: 0 })),
        ];
        for (tag, zero) in cases {
            let (elements, cell) = read(tag, &[], 3).unwrap();
            assert_eq!(cell, zero, "array {tag:#x}");
            assert!(elements.is_empty(), "array {tag:#x} not grown by a read");
        }
    }

    /// ReadArrayElement (0x00A2F840) after WriteArrayElement (0x00A2EC20): a gap the write left is inside the array
    /// (0x00A2F969), so it reads as the write's 0 fill: an object's is id 0, not the OBJECT_INVALID past the end.
    #[test]
    fn read_array_element_reads_a_gap_as_the_writes_zero() {
        let (_, cell) = read(0x43, &[(Value::Object(9), 2)], 1).unwrap();
        assert_eq!(cell, Value::Object(0));
        let (_, cell) = read(0x43, &[(Value::Object(9), 2)], 3).unwrap();
        assert_eq!(cell, Value::Object(OBJECT_INVALID));
    }

    #[test]
    fn an_index_past_1024_fails_the_script() {
        // int[] a; print(a[1025]): past the exe's cap, the script fails (-649); a[1024] is a
        // default.
        for (index, fails) in [(1024, false), (1025, true), (-1, true)] {
            let (_, result) = run(vec![
                Op::RsAdd(Kind::Array(0x40)),
                Op::Const(Value::Int(index)),
                Op::CpAlToPSp { offset: -8, size: 4 },
                Op::Action {
                    command: PRINT_FLOAT,
                    args: 1,
                },
                Op::Retn,
            ]);
            assert_eq!(result.is_err(), fails, "index {index}");
        }
    }

    #[test]
    fn an_element_past_the_end_is_its_types_zero() {
        // int[] a; print(a[0]): an empty array's first element (as cir000ip_fade_jump reads a
        // GetNearestObjectByTag that found nothing) reads as 0.
        let (host, result) = run(vec![
            Op::RsAdd(Kind::Array(0x40)),
            Op::Const(Value::Int(0)),
            Op::CpAlToPSp { offset: -8, size: 4 },
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["0"]);
        assert_eq!(
            crate::scripting::value::element_kind(0x43).map(Kind::default_value),
            Some(Value::Object(OBJECT_INVALID))
        );
    }

    #[test]
    fn a_loop_without_end_is_stopped() {
        let script = Arc::new(Script::assemble("forever", vec![Op::Nop, Op::Jmp(-2)]));
        let mut machine = Machine {
            budget: 1000,
            ..Machine::default()
        };
        let error = machine.run(&script, &mut Recorder::default()).unwrap_err();
        assert!(error.what.contains("out of instructions"), "{error}");
    }

    #[test]
    fn vectors_and_structs() {
        let (host, result) = run(vec![
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Float(3.0)),
            Op::Const(Value::Float(2.0)),
            Op::Mul(Pair::VectorFloat),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Float(4.0)),
            Op::Const(Value::Float(6.0)),
            Op::Equal(Pair::VectorVector),
            Op::Action {
                command: PRINT_FLOAT,
                args: 1,
            },
            Op::Retn,
        ]);
        result.unwrap();
        assert_eq!(host.printed, ["1"]);
    }

    #[test]
    fn get_return_integer_answers_the_int_a_run_returned() {
        // CVirtualMachine::GetReturnInteger (0x00A2D1B0): a return of type 3 answers its value (+0x5C, 0x00A2D1C9).
        let mut m = Machine::default();
        m.push(Value::Int(4));
        assert_eq!(m.return_integer(), Some(4));
        let mut m = Machine::default();
        m.push(Value::Int(-1));
        assert_eq!(m.return_integer(), Some(-1));
    }

    #[test]
    fn get_return_integer_answers_nothing_for_a_return_of_another_type() {
        // 0x00A2D1B0..0x00A2D1B8: a type other than 3 at +0x58 answers 0, nothing written.
        let mut m = Machine::default();
        m.push(Value::Float(4.0));
        assert_eq!(m.return_integer(), None);
        let mut m = Machine::default();
        m.push(Value::String(Arc::from("4")));
        assert_eq!(m.return_integer(), None);
    }

    #[test]
    fn get_return_integer_answers_nothing_when_no_value_was_returned() {
        // RunLoadedScript zeroes the return type (0x00A31D53); RunScript fills it only for one cell left (0x00A3202F).
        let m = Machine::default();
        assert_eq!(m.return_integer(), None);
        let mut m = Machine::default();
        m.push(Value::Int(4));
        m.push(Value::Int(5));
        assert_eq!(m.return_integer(), None);
    }

    fn three_cells() -> Machine {
        let mut m = Machine::default();
        for i in 1..=3 {
            m.push(Value::Int(i));
        }
        m
    }

    /// StackPopCells (0x00A2F780): a count within the depth truncates to depth - count (0x00A2F79C), the cells below kept.
    #[test]
    fn stack_pop_cells_drops_that_many_from_the_top() {
        let mut m = three_cells();
        m.pop_cells(2).unwrap();
        assert_eq!(m.stack(), [Value::Int(1)]);
        let mut m = three_cells();
        m.pop_cells(1).unwrap();
        assert_eq!(m.stack(), [Value::Int(1), Value::Int(2)]);
    }

    /// StackPopCells (0x00A2F780): count - 1 < depth (0x00A2F796) lets the whole depth go.
    #[test]
    fn stack_pop_cells_may_empty_the_stack() {
        let mut m = three_cells();
        m.pop_cells(3).unwrap();
        assert!(m.stack().is_empty());
    }

    /// StackPopCells (0x00A2F780): a count past the depth answers 0 (0x00A2F7AC), nothing dropped.
    #[test]
    fn stack_pop_cells_refuses_more_than_the_depth() {
        let mut m = three_cells();
        assert!(m.pop_cells(4).is_err());
        assert_eq!(m.stack(), [Value::Int(1), Value::Int(2), Value::Int(3)]);
        let mut m = Machine::default();
        assert!(m.pop_cells(1).is_err());
    }

    /// StackPopCells (0x00A2F780): a count of 0 or below answers 0 (0x00A2F79A), nothing dropped.
    #[test]
    fn stack_pop_cells_refuses_a_count_not_above_zero() {
        let mut m = three_cells();
        assert!(m.pop_cells(0).is_err());
        assert!(m.pop_cells(-1).is_err());
        assert!(m.pop_cells(i32::MIN).is_err());
        assert_eq!(m.stack(), [Value::Int(1), Value::Int(2), Value::Int(3)]);
    }

    /// A host with no commands that takes every delay, for the machine's settling after a run.
    #[derive(Default)]
    struct Plain;

    fn run_plain(ops: Vec<Op>) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut machine = Machine::default();
        let mut host = Plain;
        let result = machine.run(&Arc::new(Script::assemble("t", ops)), &mut host);
        (result, machine.stack().to_vec())
    }

    /// `RunLoadedScript` (0x00A31D00, 0x00A31DFA): a run that failed leaves the stack at its size when the run began.
    #[test]
    fn run_loaded_script_0x00a31dfa_cuts_the_stack_of_a_failed_run() {
        let (result, stack) = run_plain(vec![
            Op::Const(Value::Int(7)),
            Op::Action {
                command: PRINT_FLOAT,
                args: 0,
            },
            Op::Retn,
        ]);
        assert!(result.is_err());
        assert!(stack.is_empty());
        // A run that went well keeps what it left: the answer.
        let (result, stack) = run_plain(vec![Op::Const(Value::Int(7)), Op::Retn]);
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(7)]);
    }

    /// `RunLoadedScript` (0x00A31D00, 0x00A31DB9): the depth it compares is the call depth (JSR and RETN, 0x00A30A6E and 0x00A30A26),
    /// not the base pointer SAVEBP moves, so a run that saves a base pointer and returns is balanced and keeps its stack.
    #[test]
    fn run_loaded_script_0x00a31db9_balance_is_the_call_depth() {
        let (result, stack) = run_plain(vec![Op::SaveBp, Op::Retn]);
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(0)]);
    }

    /// `RunLoadedScript` (0x00A31D00, 0x00A31E2C): after a delay the implementer took (the byte at +0x1758 cleared, 0x00A31AF4)
    /// the stack goes back to its starting size.
    #[test]
    fn run_loaded_script_0x00a31e2c_cuts_the_stack_after_a_delay() {
        let (result, stack) = run_plain(vec![
            Op::Const(Value::Int(7)),
            Op::StoreState {
                resume: 10,
                bp: 0,
                sp: 0,
            },
            Op::Const(Value::Float(1.0)),
            Op::WaitFor,
            Op::Retn,
        ]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
    }

    /// `CVirtualMachine::RunScript` (0x00A31E70) runs the script for the object its caller gives (stored for the slot at
    /// 0x00A31F35): that is what OBJECT_SELF pushes.
    #[test]
    fn run_script_0x00a31e70_runs_for_the_callers_object() {
        let mut machine = Machine {
            caller: 0x42,
            ..Machine::default()
        };
        let script = Arc::new(Script::assemble("t", vec![Op::SelfObject, Op::Retn]));
        machine.run(&script, &mut Plain).unwrap();
        assert_eq!(machine.stack(), [Value::Object(0x42)]);
    }

    /// `CVirtualMachine::RunScript` (0x00A31E70): the outermost run starts on a cleared stack (`CVirtualMachineStack::Clear`
    /// at 0x00A31ED0): what a previous run left is gone, and a void script leaves nothing and no return integer.
    #[test]
    fn run_script_0x00a31ed0_the_outermost_run_starts_on_an_empty_stack() {
        let mut machine = Machine::default();
        let first = Arc::new(Script::assemble("t", vec![Op::Const(Value::Int(7)), Op::Retn]));
        machine.run(&first, &mut Plain).unwrap();
        assert_eq!(machine.return_integer(), Some(7));
        let void = Arc::new(Script::assemble("t", vec![Op::Retn]));
        machine.run(&void, &mut Plain).unwrap();
        assert!(machine.stack().is_empty());
        assert!(machine.left_balanced());
        assert_eq!(machine.return_integer(), None);
    }

    /// `CVirtualMachine::RunScript` (0x00A31E70): one cell left, an int (type 3, `CMP [EDX+EBX*4],3` at 0x00A32023), is the
    /// run's return integer (+0x58 = 3, +0x5C its value, 0x00A3202F), and the run counts as run (1 at 0x00A32051).
    #[test]
    fn run_script_0x00a3202f_a_single_int_left_is_the_return_integer() {
        let (result, stack) = run_plain(vec![Op::Const(Value::Int(-3)), Op::Retn]);
        assert!(result.is_ok());
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v);
        }
        assert!(machine.left_balanced());
        assert_eq!(machine.return_integer(), Some(-3));
    }

    /// `CVirtualMachine::RunScript` (0x00A31E70): one cell left that is not an int still counts as run (1 at 0x00A32051), but
    /// the type test at 0x00A32023 skips the store: no return integer.
    #[test]
    fn run_script_0x00a32023_a_single_cell_of_another_type_is_run_with_no_return_integer() {
        for v in [Value::Float(2.0), Value::String(Arc::from("2")), Value::Object(2)] {
            let mut machine = Machine::default();
            let script = Arc::new(Script::assemble("t", vec![Op::Const(v.clone()), Op::Retn]));
            machine.run(&script, &mut Plain).unwrap();
            assert!(machine.left_balanced(), "{v:?}");
            assert_eq!(machine.return_integer(), None, "{v:?}");
        }
    }

    impl Host for Plain {
        fn call(&mut self, _: &mut Machine, command: u16, _: u8) -> Result<(), String> {
            Err(format!("command {command}"))
        }
        fn wait_for(&mut self, _: f32, _: SavedState) -> Result<(), String> {
            Ok(())
        }
    }
}
