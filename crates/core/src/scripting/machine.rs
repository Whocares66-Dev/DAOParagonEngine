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
/// fails once the depth has reached 0x80 (`CVirtualMachine::PushReturnAddress` 0x00A2D180, `CMP ECX,0x80` at 0x00A2D1A0).
const RETURNS_MAX: usize = 0x80;

/// How many scripts may be running at once, one inside another: the exe has ten slots, and neither loading a script
/// nor resuming one takes an eleventh (`CVirtualMachine::LoadScript` 0x00A2DC10, the test at 0x00A2DDB0; `PushScript` 0x00A2DE20, its -0x279).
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

/// SHRIGHTII as `RunScriptChunk` (0x00A301B0) does it: a number at or above 0 is shifted (`SAR EAX, CL` at 0x00A312D1);
/// one below 0 is negated, shifted and negated again (`NEG`, `SAR`, `NEG` at 0x00A312BB..0x00A312C1), so it rounds toward
/// zero where a plain arithmetic shift rounds down. The count is the low five bits of the operand, as the processor takes
/// `CL`; the least int negates to itself, so its answer is the shifted value's negation.
fn shift_right(a: i32, by: i32) -> i32 {
    if a < 0 {
        a.wrapping_neg().wrapping_shr(by as u32).wrapping_neg()
    } else {
        a.wrapping_shr(by as u32)
    }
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

    /// What `RunLoadedScript` (0x00A31D00) does once the chunk has run, with the stack's size as the run began (`entry_len`,
    /// 0x00A31D34): where the run failed (a negative result, 0x00A31DA8) or its delay flag was cleared (0x00A31E25), the
    /// stack goes back to its size at the start (0x00A31DFA..0x00A31E12, 0x00A31E2C..0x00A31E42, which write the stack's
    /// count and the return depth at +0x1750 and nothing else). The exe does not write the base pointer there; this
    /// machine also puts it back (`entry_bp`), which nothing can tell apart while each run has a machine of its own: the
    /// next run begins with its own base. The failure itself is the `Error` the run returns, which the caller
    /// logs, where the exe tells the implementer (slot 0x10, 0x00A31DF8). The other test there, the depth at +0x1750 against
    /// the one `RunScript` set at +0x1754 (0x00A31DB9, 0x00A31DBF), is the call depth: JSR pushes its return address on that
    /// stack with `PushReturnAddress` (0x00A2D180, from 0x00A30A6E) and RETN pops it with `PopReturnAddress` (0x00A2D140, from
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

    /// Whether the run has a valid `OBJECT_SELF`: the flag `RunScript` (0x00A31E70) is given with the object and keeps for
    /// the run (VM +0x16E8, handed to the command implementer at +4), which four commands test (GetPCSpeaker 0x00661870,
    /// GetItemPossessedBy 0x0065CBA0, CommandStartConversation 0x0066E1F0, CreateItemOnObject 0x00673630). Every caller
    /// that passes it clear passes the object -1 with it (a conversation's end and abort scripts 0x00692xxx, a script run
    /// on a target not found 0x00653E99), and the callers that pass it set run on an object's id, so here it is the
    /// caller being an id at all.
    pub fn self_valid(&self) -> bool {
        self.caller != crate::scripting::value::OBJECT_INVALID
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
            Op::ShRight => self.ints(shift_right)?,
            // USHRIGHTII is not unsigned in the exe: `SAR EDX, CL` at 0x00A3131C, the sign kept.
            Op::UShRight => self.ints(|a, b| a.wrapping_shr(b as u32))?,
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
            // MOVSP (`RunScriptChunk` 0x00A301B0) is `Truncate(sp - (-offset >> 2))`, and `Truncate` (0x00A2F390) does
            // nothing where the count asked for is not below the stack's: an operand above 0 leaves the stack as it is.
            Op::MovSp(offset) => {
                if let Ok(cells) = usize::try_from(offset.wrapping_neg() >> 2) {
                    let keep = self.stack.len().checked_sub(cells).ok_or("MOVSP past the stack")?;
                    self.stack.truncate(keep);
                }
            }
            Op::Jmp(by) => return Self::jump(script, instruction.offset, *by).map(Some),
            Op::Jsr(by) => {
                // `PushReturnAddress` 0x00A2D180 stores the address, then answers whether the depth is still below 0x80; JSR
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
                RETURNS.set(RETURNS.get().saturating_sub(1)); // `PopReturnAddress` 0x00A2D140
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
            Op::DecISp(offset) => self.add_to(self.cell_from_top(*offset)?, -1),
            Op::IncISp(offset) => self.add_to(self.cell_from_top(*offset)?, 1),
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
            Op::DecIBp(offset) => self.add_to(self.cell_from_bp(*offset)?, -1),
            Op::IncIBp(offset) => self.add_to(self.cell_from_bp(*offset)?, 1),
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

    /// `CVirtualMachineStack::AddToInteger` (0x00A2D110), which INC and DEC call: the cell is stepped only where its tag
    /// is the integer's (`CMP [EDX+EAX*4], 3; JNZ` at 0x00A2D121); a cell of another type is left as it is and the run
    /// goes on, the opcode's case moving past the instruction whatever was answered.
    fn add_to(&mut self, at: usize, by: i32) {
        if let Value::Int(i) = &mut self.stack[at] {
            *i = i.wrapping_add(by);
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

    /// Pops two numbers and pushes how they order by `f`. Two floats with a NaN among them are unordered, and every
    /// ordering then pushes 0: GEQ, GT, LT and LEQ (0x0D to 0x10) test the x87 flags of `FCOMPP` (0x00A311A6,
    /// 0x00A311E6, 0x00A31203, 0x00A311BF) so that the unordered case, C0, C2 and C3 all set, takes the push of 0
    /// (0x00A30EDC's `JNP`, 0x00A3120A's `JNE`, 0x00A311C6's `JE` not taken), and the run goes on.
    fn compare(&mut self, pair: Pair, f: impl Fn(std::cmp::Ordering) -> bool) -> Result<(), String> {
        let order = match pair {
            Pair::IntInt => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                Some(a.cmp(&b))
            }
            Pair::FloatFloat => {
                let b = self.pop_float()?;
                let a = self.pop_float()?;
                a.partial_cmp(&b)
            }
            other => return Err(format!("an order of {other:?}")),
        };
        self.stack.push(Value::Int(i32::from(order.is_some_and(f))));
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
/// compared whichever each is. An engine structure (tags 0x10 to 0x19) is compared by the implementer's slot +0x1C
/// (0x00A30BC0 to 0x00A30BE4: `CompareGameDefinedStructure` 0x00652CF0, [`crate::scripting::value::Engine::script_equals`]): by its contents
/// as its type has them, a null one equal to none. An int, a float and an object are compared by value. A cell of
/// any other tag, an array's among them, has no case: the tag less 0x10 is above 9 and the run ends with -648 (`JA
/// 0x00A31BCF` at 0x00A30BAA), so no two arrays are ever compared by a script.
fn same_cell(a: &Value, b: &Value) -> Result<bool, String> {
    Ok(match (a, b) {
        (Value::String(a) | Value::Resource(a), Value::String(b) | Value::Resource(b)) => a.eq_ignore_ascii_case(b),
        (_, Value::Array(tag, _)) => return Err(format!("a comparison of a cell tagged {tag:#x} (-648)")),
        (Value::Engine(a), Value::Engine(b)) => a.script_equals(b),
        _ => a == b,
    })
}
