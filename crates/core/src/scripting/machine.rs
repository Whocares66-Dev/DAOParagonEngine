//! The instructions and the machine that runs them.

use crate::math::Vec3;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::scripting::value::{Kind, OBJECT_INVALID, Value, element_kind};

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
            Self::CpDownSp { .. } | Self::CpTopSp { .. } | Self::CpDownBp { .. } | Self::CpTopBp { .. } => 8,
            Self::Const(Value::String(s)) => 4 + s.len() as u32,
            Self::Const(_) => 6,
            Self::Action { .. } => 5,
            Self::Equal(Pair::Structs(_)) | Self::NotEqual(Pair::Structs(_)) => 4,
            Self::MovSp(_)
            | Self::Jmp(_)
            | Self::Jsr(_)
            | Self::Jz(_)
            | Self::Jnz(_)
            | Self::DecISp(_)
            | Self::IncISp(_)
            | Self::DecIBp(_)
            | Self::IncIBp(_) => 6,
            Self::Destruct { .. } => 8,
            Self::StoreState { .. } => 10,
            Self::CpSpToAl { .. } | Self::CpBpToAl { .. } | Self::CpAlToPSp { .. } | Self::CpAlToPBp { .. } => 8,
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

const INVALID_TARGET: u32 = u32::MAX;

/// A compiled script's instructions, in order.
#[derive(Debug)]
pub struct Script {
    pub name: String,
    code: Vec<Instruction>,
    /// Pre-resolved target instruction index for jump/store-state instructions (`INVALID_TARGET` if invalid or unused).
    targets: Vec<u32>,
}

impl Script {
    pub fn new(name: impl Into<String>, code: Vec<Instruction>) -> Self {
        let sorted = code.windows(2).all(|w| w[0].offset < w[1].offset);
        let at_map = (!sorted).then(|| {
            code.iter()
                .enumerate()
                .map(|(i, c)| (c.offset, i))
                .collect::<HashMap<u32, usize>>()
        });
        let resolve = |from: u32, by: i32| -> u32 {
            let Ok(target) = u32::try_from(i64::from(from) + i64::from(by)) else {
                return INVALID_TARGET;
            };
            let idx = if let Some(map) = &at_map {
                map.get(&target).copied()
            } else {
                code.binary_search_by_key(&target, |c| c.offset).ok()
            };
            idx.and_then(|i| u32::try_from(i).ok())
                .filter(|&i| i != INVALID_TARGET)
                .unwrap_or(INVALID_TARGET)
        };
        let targets = code
            .iter()
            .map(|c| match &c.op {
                Op::Jmp(by) | Op::Jsr(by) | Op::Jz(by) | Op::Jnz(by) => resolve(c.offset, *by),
                Op::StoreState { resume, .. } => resolve(c.offset, i32::from(*resume)),
                _ => INVALID_TARGET,
            })
            .collect();
        Self {
            name: name.into(),
            code,
            targets,
        }
    }

    /// Resolves the precomputed jump target for instruction `at`, or formats the invalid-jump error.
    fn target(&self, at: usize, from: u32, by: i32) -> Result<usize, String> {
        let idx = self.targets[at];
        if idx == INVALID_TARGET {
            let target = i64::from(from) + i64::from(by);
            Err(format!("a jump to {target}, no instruction there"))
        } else {
            Ok(idx as usize)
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
/// fails once the depth has reached 0x80 (`CVirtualMachine::PushReturnAddress` 0x00A2D180, `CMP ECX,0x80` at
/// 0x00A2D1A0).
const RETURNS_MAX: usize = 0x80;

/// How many scripts may be running at once, one inside another: the exe has ten slots, and neither loading a script nor
/// resuming one takes an eleventh (`CVirtualMachine::LoadScript` 0x00A2DC10, the test at 0x00A2DDB0; `PushScript`
/// 0x00A2DE20, its -0x279).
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
/// one below 0 is negated, shifted and negated again (`NEG`, `SAR`, `NEG` at 0x00A312BB..0x00A312C1), so it rounds
/// toward zero where a plain arithmetic shift rounds down. The count is the low five bits of the operand, as the
/// processor takes `CL`; the least int negates to itself, so its answer is the shifted value's negation.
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

    /// What `RunLoadedScript` (0x00A31D00) does once the chunk has run, with the stack's size as the run began
    /// (`entry_len`, 0x00A31D34): where the run failed (a negative result, 0x00A31DA8) or its delay flag was cleared
    /// (0x00A31E25), the stack goes back to its size at the start (0x00A31DFA..0x00A31E12, 0x00A31E2C..0x00A31E42,
    /// which write the stack's count and the return depth at +0x1750 and nothing else). The exe does not write the base
    /// pointer there; this machine also puts it back (`entry_bp`), which nothing can tell apart while each run has a
    /// machine of its own: the next run begins with its own base. The failure itself is the `Error` the run returns,
    /// which the caller logs, where the exe tells the implementer (slot 0x10, 0x00A31DF8). The other test there, the
    /// depth at +0x1750 against the one `RunScript` set at +0x1754 (0x00A31DB9, 0x00A31DBF), is the call depth: JSR
    /// pushes its return address on that stack with `PushReturnAddress` (0x00A2D180, from 0x00A30A6E) and RETN pops it
    /// with `PopReturnAddress` (0x00A2D140, from 0x00A30A26), `RunLoadedScript` having pushed the -1 that ends the run
    /// (0x00A31D64). SAVEBP and RESTOREBP keep the value stack's base (+0x173c), not that depth. A run here ends when
    /// RETN finds `calls` empty, which is that -1, so the depth is the one it began at and the test never fires. The
    /// pair at +0x58/+0x5C that `RunLoadedScript` zeroes (0x00A31D53, 0x00A31D56) is `RunScript`'s to fill
    /// (0x00A3202F), and [`Machine::return_integer`] reads it off the stack.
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
    /// Every caller that passes it clear passes the object -1 with it (a conversation's end and abort scripts
    /// 0x00692xxx, a script run on a target not found 0x00653E99), and the callers that pass it set run on an object's
    /// id, so here it is the caller being an id at all.
    pub fn self_valid(&self) -> bool {
        self.caller != OBJECT_INVALID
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
        match self.stack.last() {
            Some(Value::String(_)) => match self.stack.pop() {
                Some(Value::String(s)) => Ok(s),
                _ => unreachable!(),
            },
            Some(top) => Err(format!("a string wanted, {top:?} found")),
            None => Err("the stack is empty".to_owned()),
        }
    }

    /// `StackPopResource` (0x00A2F5F0): the top cell's tag must be 0x60, a resource (`CMP [cell type],0x60` and the
    /// `JNZ` at 0x00A2F61B); a string's 5 fails the pop and the script with it (-639), the stack untouched.
    pub fn stack_pop_resource(&mut self) -> Result<Arc<str>, String> {
        match self.stack.last() {
            Some(Value::Resource(_)) => match self.stack.pop() {
                Some(Value::Resource(s)) => Ok(s),
                _ => unreachable!(),
            },
            Some(top) => Err(format!("a resource wanted, {top:?} found")),
            None => Err("the stack is empty".to_owned()),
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
        let mut spent = SPENT.get();
        loop {
            let Some(instruction) = script.code.get(at) else {
                SPENT.set(spent);
                return Err(Self::fail(
                    script,
                    script.code.last().map_or(0, |c| c.offset),
                    "ran off the end",
                ));
            };
            // One count for the outermost run and all inside it, added before the instruction and tested at once
            // (0x00A3029B): the instruction that brings it to the limit is not run. A nested run that ends so leaves
            // the count there, and the run that started it fails at its own next instruction.
            spent += 1;
            if spent >= BUDGET {
                SPENT.set(spent);
                return Err(Self::fail(
                    script,
                    instruction.offset,
                    "out of instructions (a loop?) (-632)",
                ));
            }
            match self.step(script, at, instruction, &mut spent, host) {
                Ok(Some(next)) => at = next,
                Ok(None) => {
                    SPENT.set(spent);
                    return Ok(());
                }
                Err(what) => {
                    SPENT.set(spent);
                    return Err(Self::fail(script, instruction.offset, what));
                }
            }
        }
    }

    fn fail(script: &Script, offset: u32, what: impl Into<String>) -> Error {
        Error {
            script: script.name.clone(),
            offset,
            what: what.into(),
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

    /// One instruction: the next to run, or None when the outermost call has returned.
    fn step(
        &mut self,
        script: &Arc<Script>,
        at: usize,
        instruction: &Instruction,
        spent: &mut u64,
        host: &mut dyn Host,
    ) -> Result<Option<usize>, String> {
        let next = at + 1;
        match &instruction.op {
            Op::CpDownSp { offset, size } => {
                let to = self.cell_from_top(*offset)?;
                self.copy_down(to, *size, "CPDOWNSP")?;
            }
            Op::RsAdd(kind) => self.stack.push(kind.default_value()),
            Op::CpTopSp { offset, size } => {
                let from = self.cell_from_top(*offset)?;
                self.copy_top(from, *size, "CPTOPSP")?;
            }
            // The compiler's OBJECT_SELF (CONST of type 6, operand 0, 0x00A301B0 case 4): the run's own object, -1 with
            // none. The decoder makes it; a constant is otherwise an object as it stands (the pool begins at 1, so an
            // id may be 0 or 1's).
            Op::SelfObject => self.stack.push(Value::Object(self.caller)),
            Op::Const(value) => self.stack.push(value.clone()),
            Op::Action { command, args } => {
                SPENT.set(*spent);
                let res = host.call(self, *command, *args);
                *spent = SPENT.get();
                res?;
            }
            Op::LogAnd => self.ints(|a, b| i32::from(a != 0 && b != 0))?,
            Op::LogOr => self.ints(|a, b| i32::from(a != 0 || b != 0))?,
            Op::IncOr => self.ints(|a, b| a | b)?,
            Op::ExcOr => self.ints(|a, b| a ^ b)?,
            Op::BoolAnd => self.ints(|a, b| a & b)?,
            Op::Equal(pair) => self.push_same(*pair, false)?,
            Op::NotEqual(pair) => self.push_same(*pair, true)?,
            Op::Geq(pair) => self.compare(*pair, std::cmp::Ordering::is_ge)?,
            Op::Gt(pair) => self.compare(*pair, std::cmp::Ordering::is_gt)?,
            Op::Lt(pair) => self.compare(*pair, std::cmp::Ordering::is_lt)?,
            Op::Leq(pair) => self.compare(*pair, std::cmp::Ordering::is_le)?,
            Op::ShLeft => self.ints(|a, b| a.wrapping_shl(b as u32))?,
            Op::ShRight => self.ints(shift_right)?,
            // USHRIGHTII is not unsigned in the exe: `SAR EDX, CL` at 0x00A3131C, the sign kept.
            Op::UShRight => self.ints(|a, b| a.wrapping_shr(b as u32))?,
            Op::Add(pair) => self.arithmetic(*pair, Arith::Add)?,
            Op::Sub(pair) => self.arithmetic(*pair, Arith::Sub)?,
            Op::Mul(pair) => self.arithmetic(*pair, Arith::Mul)?,
            Op::Div(pair) => self.arithmetic(*pair, Arith::Div)?,
            Op::Mod => {
                if let [.., Value::Int(a), Value::Int(b)] = self.stack.as_mut_slice() {
                    let (lhs, rhs) = (*a, *b);
                    // MOD's divisor is tested before the IDIV (`TEST ECX,ECX; JZ 0x00A31BD8` at 0x00A316BA).
                    if rhs == 0 {
                        self.stack.truncate(self.stack.len() - 2);
                        return Err(DIVISION_BY_ZERO.into());
                    }
                    *a = lhs.wrapping_rem(rhs);
                    self.stack.pop();
                } else {
                    let b = self.pop_int()?;
                    let a = self.pop_int()?;
                    if b == 0 {
                        return Err(DIVISION_BY_ZERO.into());
                    }
                    self.stack.push(Value::Int(a.wrapping_rem(b)));
                }
            }
            Op::Neg(Kind::Int) => self.mutate_top_int(i32::wrapping_neg)?,
            Op::Neg(Kind::Float) => match self.stack.last_mut() {
                Some(Value::Float(a)) => *a = -*a,
                Some(top) => return Err(format!("a float wanted, {top:?} found")),
                None => return Err("the stack is empty".to_owned()),
            },
            Op::Neg(kind) => return Err(format!("NEG of {kind:?}")),
            Op::Comp => self.mutate_top_int(|a| !a)?,
            // MOVSP (`RunScriptChunk` 0x00A301B0) is `Truncate(sp - (-offset >> 2))`, and `Truncate` (0x00A2F390) does
            // nothing where the count asked for is not below the stack's: an operand above 0 leaves the stack as it is.
            Op::MovSp(offset) => {
                if let Ok(cells) = usize::try_from(offset.wrapping_neg() >> 2) {
                    let keep = self.stack.len().checked_sub(cells).ok_or("MOVSP past the stack")?;
                    self.stack.truncate(keep);
                }
            }
            Op::Jmp(by) => return script.target(at, instruction.offset, *by).map(Some),
            Op::Jsr(by) => {
                // `PushReturnAddress` 0x00A2D180 stores the address, then answers whether the depth is still below
                // 0x80; JSR ends the run with -638 when it is not (`JZ 0x00A31BBA` at 0x00A30A75).
                self.calls.push(next);
                let depth = RETURNS.with(|c| {
                    let d = c.get() + 1;
                    c.set(d);
                    d
                });
                if depth >= RETURNS_MAX {
                    return Err(format!("{RETURNS_MAX} return addresses (-638)"));
                }
                return script.target(at, instruction.offset, *by).map(Some);
            }
            Op::Jz(by) => {
                if self.pop_int()? == 0 {
                    return script.target(at, instruction.offset, *by).map(Some);
                }
            }
            Op::Jnz(by) => {
                if self.pop_int()? != 0 {
                    return script.target(at, instruction.offset, *by).map(Some);
                }
            }
            Op::Retn => {
                RETURNS.with(|c| c.set(c.get().saturating_sub(1))); // `PopReturnAddress` 0x00A2D140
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
                let keep = usize::from(*keep_size / 4);
                let end = from + keep;
                if end > self.stack.len() {
                    return Err("DESTRUCT keeps past the stack".into());
                }
                if keep == 0 {
                    self.stack.truncate(start);
                } else {
                    self.stack.truncate(end);
                    self.stack.drain(start..from);
                }
            }
            Op::Not => self.mutate_top_int(|a| i32::from(a == 0))?,
            Op::DecISp(offset) => self.add_to(self.cell_from_top(*offset)?, -1),
            Op::IncISp(offset) => self.add_to(self.cell_from_top(*offset)?, 1),
            Op::CpDownBp { offset, size } => {
                let to = self.cell_from_bp(*offset)?;
                self.copy_down(to, *size, "CPDOWNBP")?;
            }
            Op::CpTopBp { offset, size } => {
                let from = self.cell_from_bp(*offset)?;
                self.copy_top(from, *size, "CPTOPBP")?;
            }
            Op::DecIBp(offset) => self.add_to(self.cell_from_bp(*offset)?, -1),
            Op::IncIBp(offset) => self.add_to(self.cell_from_bp(*offset)?, 1),
            // The opcode loop is `CVirtualMachine::RunScriptChunk` (0x00A301B0); WAITUNTIL (0x2F) and
            // STOREWAITUNTILTIMER (0x36) are not run, no shipped file has them. SAVEBP (0x00a30f5a): the stack's size
            // is taken before the old base pointer is pushed, and becomes the base pointer: BP names the saved cell, so
            // `CPTOPBP -4` (0x00a307fd: BP minus the offset's cells, as CPTOPSP counts from SP) is the last global, not
            // the saved BP (#239: den600pt_bigfight's resource global).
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
                let resume = script.target(at, instruction.offset, i32::from(*resume))?;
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
                SPENT.set(*spent);
                let res = host.wait_for(seconds, state);
                *spent = SPENT.get();
                res?;
                // The implementer took the frame (0x00A31AF4 clears the byte at +0x1758): the run keeps nothing on the
                // stack.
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
                    // The array store 0x00A2EC20 (DAOLib dev/NCS.md): an index above 1024 fails the run (above,
                    // 0x00A2EC7A); a value whose type is not the array's element type (the tag mapped by 0x00A2D010,
                    // compared at 0x00A2ECA8, the mismatch jumping to 0x00A2EE30) is not stored and the store still
                    // succeeds (the function returns 1); a write past the end grows the array to index + 1 with the
                    // resize helper, and the gap is filled with 0: for the object, string, resource and structure
                    // arrays that is 0x0063D330 = 0x005D26E0(n, 0), so an object's gap is the id 0, not OBJECT_INVALID,
                    // and a string's gap a null (read as an empty one). The int and float arrays resize with 0x005AE960
                    // (`vector<int>::resize(n, 0)`, called at 0x00A2ECEE) and 0x00534B10
                    // (`vector<float>::resize(n, 0)`, at 0x00A2ED30): the same 0 fill.
                    // CALL 0x00A2D010 at 0x00A2EC9E, CMP at 0x00A2ECA8
                    Value::Array(tag, _) if element_kind(*tag).map(Kind::byte) != Some(value.type_byte()) => {}
                    // The element is written into the vector every copy of the array shares (the cell's `ScriptArray`
                    // points at the one `ScriptArrayRef`, 0x00A2D260): a script reads it through any of them.
                    Value::Array(tag, elements) => {
                        let gap = match element_kind(*tag) {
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
                        .or_else(|| element_kind(*tag).map(Kind::default_value)),
                    v => return Err(format!("an array wanted, {v:?} found")),
                };
                self.stack
                    .push(element.ok_or_else(|| format!("array element {index} is not there"))?);
            }
            Op::AbortScript => return Ok(None),
        }
        Ok(Some(next))
    }

    /// Mutates the top `Value::Int` cell in place without popping and re-pushing.
    fn mutate_top_int(&mut self, f: impl FnOnce(i32) -> i32) -> Result<(), String> {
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
    fn copy_down(&mut self, to: usize, size: u16, op: &str) -> Result<(), String> {
        let cells = usize::from(size / 4);
        let from = self
            .stack
            .len()
            .checked_sub(cells)
            .ok_or_else(|| format!("{op} past the stack"))?;
        if to + cells > self.stack.len() {
            return Err(format!("{op} past the stack"));
        }
        if cells == 1 {
            self.stack[to] = self.stack[from].clone();
        } else if to + cells <= from {
            let (dst, src) = self.stack.split_at_mut(from);
            dst[to..to + cells].clone_from_slice(&src[..cells]);
        } else {
            for i in 0..cells {
                self.stack[to + i] = self.stack[from + i].clone();
            }
        }
        Ok(())
    }

    /// CPTOPSP and CPTOPBP (`op` in the error): a copy of the `size` bytes from the cell `from` on pushed.
    fn copy_top(&mut self, from: usize, size: u16, op: &str) -> Result<(), String> {
        let cells = usize::from(size / 4);
        let end = from + cells;
        if end > self.stack.len() {
            return Err(format!("{op} past the stack"));
        }
        if cells == 1 {
            self.stack.push(self.stack[from].clone());
        } else {
            self.stack.extend_from_within(from..end);
        }
        Ok(())
    }

    fn ints(&mut self, f: impl Fn(i32, i32) -> i32) -> Result<(), String> {
        if let [.., Value::Int(a), Value::Int(b)] = self.stack.as_mut_slice() {
            let rhs = *b;
            *a = f(*a, rhs);
            self.stack.pop();
            return Ok(());
        }
        let b = self.pop_int()?;
        let a = self.pop_int()?;
        self.stack.push(Value::Int(f(a, b)));
        Ok(())
    }

    /// `CVirtualMachineStack::AddToInteger` (0x00A2D110), which INC and DEC call: the cell is stepped only where its
    /// tag is the integer's (`CMP [EDX+EAX*4], 3; JNZ` at 0x00A2D121); a cell of another type is left as it is and the
    /// run goes on, the opcode's case moving past the instruction whatever was answered.
    fn add_to(&mut self, at: usize, by: i32) {
        if let Value::Int(i) = &mut self.stack[at] {
            *i = i.wrapping_add(by);
        }
    }

    /// Pops two operands and pushes whether they are equal (or unequal when `invert`), as EQUAL and NEQUAL compare
    /// them (0x00A30B18 to 0x00A30C1D): cell by cell from the top down, each by its own tag ([`same_cell`]), stopping at
    /// the first pair that differs (`CMP BL,1; JNZ` at 0x00A30B18), so a cell the comparison cannot take ends the run
    /// only when it is reached.
    fn push_same(&mut self, pair: Pair, invert: bool) -> Result<(), String> {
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
    fn compare(&mut self, pair: Pair, f: impl Fn(std::cmp::Ordering) -> bool) -> Result<(), String> {
        let order = match (pair, self.stack.as_mut_slice()) {
            (Pair::IntInt, [.., Value::Int(a), Value::Int(b)]) => {
                *a = i32::from(f((*a).cmp(b)));
                self.stack.pop();
                return Ok(());
            }
            (Pair::FloatFloat, [.., Value::Float(a), Value::Float(b)]) => {
                let ans = i32::from((*a).partial_cmp(b).is_some_and(f));
                let len = self.stack.len();
                self.stack[len - 2] = Value::Int(ans);
                self.stack.pop();
                return Ok(());
            }
            (Pair::IntInt, _) => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                Some(a.cmp(&b))
            }
            (Pair::FloatFloat, _) => {
                let b = self.pop_float()?;
                let a = self.pop_float()?;
                a.partial_cmp(&b)
            }
            (other, _) => return Err(format!("an order of {other:?}")),
        };
        self.stack.push(Value::Int(i32::from(order.is_some_and(f))));
        Ok(())
    }

    fn arithmetic(&mut self, pair: Pair, op: Arith) -> Result<(), String> {
        match pair {
            Pair::IntInt => {
                if let [.., Value::Int(a), Value::Int(b)] = self.stack.as_mut_slice() {
                    let (lhs, rhs) = (*a, *b);
                    match op.ints(lhs, rhs) {
                        Ok(v) => {
                            *a = v;
                            self.stack.pop();
                            return Ok(());
                        }
                        Err(e) => {
                            self.stack.truncate(self.stack.len() - 2);
                            return Err(e.into());
                        }
                    }
                }
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                let v = op.ints(a, b)?;
                self.stack.push(Value::Int(v));
            }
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
enum Arith {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::value::{Engine, INTS};

    #[derive(Default)]
    struct TestHost {
        saved: Vec<SavedState>,
        waited: Vec<(f32, SavedState)>,
        wait_succeeds: bool,
        nested_scripts: HashMap<String, Arc<Script>>,
        out: Vec<i32>,
    }

    impl Host for TestHost {
        fn call(&mut self, machine: &mut Machine, command: u16, _args: u8) -> Result<(), String> {
            match command {
                1 => self.out.push(machine.pop_int()?),
                2 => {
                    let s = machine.stack_pop_command()?;
                    self.saved.push(s);
                }
                3 => {
                    let Value::String(name) = machine.pop()? else {
                        return Err("expected script name".into());
                    };
                    let script = self
                        .nested_scripts
                        .get(name.as_ref())
                        .ok_or_else(|| format!("missing script {name}"))?
                        .clone();
                    let mut sub = Machine::default();
                    sub.run(&script, self).map_err(|e| e.to_string())?;
                }
                other => return Err(format!("unknown command {other}")),
            }
            Ok(())
        }

        fn wait_for(&mut self, seconds: f32, state: SavedState) -> Result<(), String> {
            if self.wait_succeeds {
                self.waited.push((seconds, state));
                Ok(())
            } else {
                Err("WAITFOR rejected".into())
            }
        }
    }

    fn run_ops(ops: Vec<Op>) -> Result<Vec<Value>, Error> {
        let mut m = Machine::default();
        let mut host = TestHost::default();
        m.run(&Arc::new(Script::assemble("test", ops)), &mut host)?;
        Ok(m.stack().to_vec())
    }

    /// `DESTRUCT` (`RunScriptChunk` `0x00A3186E..0x00A3194B`) keeps `keep_size` bytes at `keep_offset`
    /// within the top `size` bytes of the stack while preserving any cells underneath.
    #[test]
    fn destruct_extracts_struct_slices_matching_exe() {
        // 3-cell struct [10, 20, 30] above sentinel 99: extract middle field (offset 4, keep 4).
        let stack = run_ops(vec![
            Op::Const(Value::Int(99)),
            Op::Const(Value::Int(10)),
            Op::Const(Value::Int(20)),
            Op::Const(Value::Int(30)),
            Op::Destruct {
                size: 12,
                keep_offset: 4,
                keep_size: 4,
            },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(99), Value::Int(20)]);

        // 4-cell struct [1, 2, 3, 4]: extract 2-cell inner struct [2, 3] (offset 4, keep 8).
        let stack = run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::Const(Value::Int(3)),
            Op::Const(Value::Int(4)),
            Op::Destruct {
                size: 16,
                keep_offset: 4,
                keep_size: 8,
            },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(2), Value::Int(3)]);

        // Extract top slice where keep_offset + keep_size == size (`0x00A318DA` skips first truncate).
        let stack = run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::Const(Value::Int(3)),
            Op::Destruct {
                size: 12,
                keep_offset: 8,
                keep_size: 4,
            },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(3)]);

        // Extract bottom slice where keep_offset == 0 (`0x00A318FA` skips copy loop).
        let stack = run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::Const(Value::Int(3)),
            Op::Destruct {
                size: 12,
                keep_offset: 0,
                keep_size: 4,
            },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(1)]);

        // Keep entire struct and keep nothing (keep_size == 0).
        let stack = run_ops(vec![
            Op::Const(Value::Int(7)),
            Op::Const(Value::Int(8)),
            Op::Destruct {
                size: 8,
                keep_offset: 0,
                keep_size: 8,
            },
            Op::Const(Value::Int(11)),
            Op::Const(Value::Int(12)),
            Op::Destruct {
                size: 8,
                keep_offset: 4,
                keep_size: 0,
            },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(7), Value::Int(8)]);

        // Underflow or slice exceeding size fails cleanly.
        assert!(
            run_ops(vec![
                Op::Const(Value::Int(1)),
                Op::Destruct {
                    size: 8,
                    keep_offset: 0,
                    keep_size: 4,
                },
                Op::Retn,
            ])
            .is_err()
        );
        assert!(
            run_ops(vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(2)),
                Op::Destruct {
                    size: 8,
                    keep_offset: 4,
                    keep_size: 8,
                },
                Op::Retn,
            ])
            .is_err()
        );
    }

    /// `CPTOPSP`/`CPTOPBP` (`0x00A307FD..0x00A308A0`) and `CPDOWNSP`/`CPDOWNBP` (`0x00A3057B..0x00A30638`)
    /// with `SAVEBP` (`0x00A30F5A`) and `RESTOREBP` (`0x00A30F7C`): multi-cell structs, overlapping
    /// downward copies, array reference aliasing (`ScriptArray_copy` `0x00A2D260`), zero-size no-ops,
    /// and out-of-bounds guards.
    #[test]
    fn stack_and_bp_copies_handle_structs_overlaps_and_bounds() {
        // Multi-cell struct pushed via CPTOPSP and written back via CPDOWNSP, including overlapping shift.
        let stack = run_ops(vec![
            Op::Const(Value::Int(10)),
            Op::Const(Value::Int(20)),
            Op::Const(Value::Int(30)),
            Op::Const(Value::Int(40)),
            // Stack: [10, 20, 30, 40]. Copy top 8 bytes [30, 40] down to offset -12 (idx 1): [10, 30, 40, 40].
            Op::CpDownSp { offset: -12, size: 8 },
            // Push copy of bottom 8 bytes [10, 30] via CPTOPSP -16.
            Op::CpTopSp { offset: -16, size: 8 },
            // Zero-size copies are no-ops (`0x00A305ED`, `0x00A30872`).
            Op::CpDownSp { offset: -4, size: 0 },
            Op::CpTopSp { offset: -4, size: 0 },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(
            stack,
            [
                Value::Int(10),
                Value::Int(30),
                Value::Int(40),
                Value::Int(40),
                Value::Int(10),
                Value::Int(30),
            ]
        );

        // Nested SAVEBP / RESTOREBP, multi-cell CPTOPBP and CPDOWNBP, and positive offset from BP.
        let stack = run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(2)),
            Op::SaveBp, // stack: [1, 2, old_bp=0], bp = 2
            Op::Const(Value::Int(3)),
            Op::SaveBp, // stack: [1, 2, 0, 3, old_bp=2], bp = 4
            // Read global pair at bp - 12 (idx 1..3 => [2, 0] is idx 1..3; let's read [1, 2] at -16).
            Op::CpTopBp { offset: -16, size: 8 },
            // Write [100, 200] over globals at bp - 16.
            Op::Const(Value::Int(100)),
            Op::Const(Value::Int(200)),
            Op::CpDownBp { offset: -16, size: 8 },
            Op::MovSp(-8),
            // Positive offset +0 from inner bp reads saved old_bp (=2).
            Op::CpTopBp { offset: 0, size: 4 },
            // Drop inner copies and restore outer bp.
            Op::MovSp(-12),
            Op::RestoreBp,
            // Read updated globals [100, 200] via outer bp (-8).
            Op::CpTopBp { offset: -8, size: 8 },
            // Clean up saved old_bp=0 and original globals? Leave them to inspect all values.
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(
            stack,
            [
                Value::Int(100),
                Value::Int(200),
                Value::Int(0),
                Value::Int(3),
                Value::Int(100),
                Value::Int(200),
            ]
        );

        // Array cell copied via CPTOPBP shares backing vector with the global array cell.
        let stack = run_ops(vec![
            Op::RsAdd(Kind::Array(INTS)),
            Op::SaveBp,
            Op::CpTopBp { offset: -4, size: 4 },
            Op::Const(Value::Int(77)),
            Op::Const(Value::Int(1)),
            Op::CpSpToAl { offset: -12, size: 4 },
            Op::MovSp(-8),
            Op::Const(Value::Int(1)),
            Op::CpAlToPBp { offset: -4, size: 4 },
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack.last(), Some(&Value::Int(77)));

        // Out-of-bounds CPDOWNSP/CPDOWNBP/CPTOPSP/CPTOPBP fail cleanly instead of panicking.
        assert!(
            run_ops(vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(2)),
                Op::CpDownSp { offset: -4, size: 8 },
                Op::Retn,
            ])
            .is_err()
        );
        assert!(
            run_ops(vec![
                Op::Const(Value::Int(1)),
                Op::CpTopSp { offset: -4, size: 8 },
                Op::Retn,
            ])
            .is_err()
        );
        assert!(
            run_ops(vec![
                Op::Const(Value::Int(1)),
                Op::CpTopBp { offset: -4, size: 4 },
                Op::Retn,
            ])
            .is_err()
        );
    }

    /// `EQUAL`/`NEQUAL` (`0x00A30A85..0x00A30C65`) compare structs cell-by-cell top-down (`0x00A30B18`),
    /// halting at the first unequal field so an unreachable array cell does not trigger `-648` (`0x00A30BAA`),
    /// compare strings/resources ASCII case-insensitively (`0x004C0A50` at `0x00A30BFE`), and treat `NaN` as unequal (`0x00A30B63`).
    #[test]
    fn struct_equality_and_inequality_match_exe_cell_order() {
        // Equal 3-cell structs with int, ASCII-case-differing string, and float (-0.0 == +0.0).
        let stack = run_ops(vec![
            Op::Const(Value::Int(5)),
            Op::Const(Value::String(Arc::from("Sword"))),
            Op::Const(Value::Float(-0.0)),
            Op::Const(Value::Int(5)),
            Op::Const(Value::String(Arc::from("sword"))),
            Op::Const(Value::Float(0.0)),
            Op::Equal(Pair::Structs(12)),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(1)]);

        // NaN field makes EQUAL return 0 and NEQUAL return 1 (`fucompp; test ah, 0x44; jp` at `0x00A30B63`).
        let stack = run_ops(vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Equal(Pair::Structs(8)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Float(f32::NAN)),
            Op::NotEqual(Pair::Structs(8)),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(0), Value::Int(1)]);

        // Top field differs before bottom array field is inspected: no -648 error (`cmp bl, 1; jne` at `0x00A30B18`).
        let stack = run_ops(vec![
            Op::RsAdd(Kind::Array(INTS)),
            Op::Const(Value::Int(1)),
            Op::RsAdd(Kind::Array(INTS)),
            Op::Const(Value::Int(2)),
            Op::Equal(Pair::Structs(8)),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(0)]);

        // When top field matches and an array field is reached, fails with -648 (`UnknownTypeOnRunTimeStack`).
        let err = run_ops(vec![
            Op::RsAdd(Kind::Array(INTS)),
            Op::Const(Value::Int(1)),
            Op::RsAdd(Kind::Array(INTS)),
            Op::Const(Value::Int(1)),
            Op::Equal(Pair::Structs(8)),
            Op::Retn,
        ])
        .unwrap_err();
        assert!(err.what.contains("-648"), "{err}");

        // Zero-byte struct comparison pushes 1 for EQUAL and 0 for NEQUAL (`0x00A30AF7..0x00A30C52`).
        let stack = run_ops(vec![
            Op::Equal(Pair::Structs(0)),
            Op::NotEqual(Pair::Structs(0)),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(1), Value::Int(0)]);

        // Engine null structures compare unequal even to themselves (`CompareGameDefinedStructure` `0x00652CF0`).
        let stack = run_ops(vec![
            Op::Const(Value::Engine(Engine::null(0x10))),
            Op::Const(Value::Engine(Engine::null(0x10))),
            Op::Equal(Pair::Structs(4)),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Int(0)]);
    }

    /// Integer `DIV` (`0x00A3139E..0x00A313BC`) and `MOD` (`0x00A3167C..0x00A316D7`) fail with `-644` (`0x00A31BD8`)
    /// on divisor 0, and `ADD`/`SUB`/`MUL`/`DIV` enforce `FloatFloat`/`IntFloat`/`FloatInt` stack types (`0x00A30DE5`, `0x00A3157C`).
    #[test]
    fn int_div_and_mod_by_zero_and_mixed_float_typing() {
        for (ops, expected) in [
            (
                vec![
                    Op::Const(Value::Int(-17)),
                    Op::Const(Value::Int(5)),
                    Op::Div(Pair::IntInt),
                    Op::Retn,
                ],
                -3,
            ),
            (
                vec![Op::Const(Value::Int(-17)), Op::Const(Value::Int(5)), Op::Mod, Op::Retn],
                -2,
            ),
            (
                vec![Op::Const(Value::Int(17)), Op::Const(Value::Int(-5)), Op::Mod, Op::Retn],
                2,
            ),
        ] {
            assert_eq!(run_ops(ops).unwrap(), [Value::Int(expected)]);
        }

        for zero_op in [Op::Div(Pair::IntInt), Op::Mod] {
            let err = run_ops(vec![
                Op::Const(Value::Int(9)),
                Op::Const(Value::Int(0)),
                zero_op,
                Op::Retn,
            ])
            .unwrap_err();
            assert!(err.what.contains("-644"), "{err}");
        }

        // Mixed int/float arithmetic must match the opcode's subtype operand order.
        let stack = run_ops(vec![
            Op::Const(Value::Int(3)),
            Op::Const(Value::Float(1.5)),
            Op::Add(Pair::IntFloat),
            Op::Const(Value::Int(2)),
            Op::Div(Pair::FloatInt),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(stack, [Value::Float(2.25)]);

        assert!(
            run_ops(vec![
                Op::Const(Value::Float(3.0)),
                Op::Const(Value::Int(2)),
                Op::Add(Pair::IntFloat),
                Op::Retn,
            ])
            .is_err()
        );
        assert!(
            run_ops(vec![
                Op::Const(Value::Int(3)),
                Op::Const(Value::Int(2)),
                Op::Mul(Pair::FloatFloat),
                Op::Retn,
            ])
            .is_err()
        );
    }

    /// Float comparisons (`0x00A31164..0x00A3121C`) use x87 `FCOMPP` (`0x00A311A6`, `0x00A311BF`, `0x00A311E6`,
    /// `0x00A31203`), pushing 0 for all four orderings on NaN and equating `-0.0` with `+0.0`.
    /// Float and vector division (`0x00A3164E`, `0x00A31541`) fail with `-644` on `+0.0` and `-0.0` (`FUCOM`),
    /// while `NaN` passes the zero test (`JNP 0x00A31BD6` at `0x00A31657`) and produces `NaN`.
    #[test]
    fn float_nan_comparisons_and_div_zero_match_x87_flags() {
        let stack = run_ops(vec![
            Op::Const(Value::Float(-0.0)),
            Op::Const(Value::Float(0.0)),
            Op::Geq(Pair::FloatFloat),
            Op::Const(Value::Float(-0.0)),
            Op::Const(Value::Float(0.0)),
            Op::Leq(Pair::FloatFloat),
            Op::Const(Value::Float(-0.0)),
            Op::Const(Value::Float(0.0)),
            Op::Gt(Pair::FloatFloat),
            Op::Const(Value::Float(-0.0)),
            Op::Const(Value::Float(0.0)),
            Op::Lt(Pair::FloatFloat),
            Op::Const(Value::Float(f32::NAN)),
            Op::Const(Value::Float(1.0)),
            Op::Geq(Pair::FloatFloat),
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Leq(Pair::FloatFloat),
            Op::Const(Value::Float(f32::NAN)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Gt(Pair::FloatFloat),
            Op::Const(Value::Float(f32::NAN)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Lt(Pair::FloatFloat),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(
            stack,
            [
                Value::Int(1),
                Value::Int(1),
                Value::Int(0),
                Value::Int(0),
                Value::Int(0),
                Value::Int(0),
                Value::Int(0),
                Value::Int(0),
            ]
        );

        for zero in [0.0_f32, -0.0_f32] {
            let err = run_ops(vec![
                Op::Const(Value::Float(1.0)),
                Op::Const(Value::Float(zero)),
                Op::Div(Pair::FloatFloat),
                Op::Retn,
            ])
            .unwrap_err();
            assert!(err.what.contains("-644"), "{err}");

            let err = run_ops(vec![
                Op::Const(Value::Float(1.0)),
                Op::Const(Value::Float(2.0)),
                Op::Const(Value::Float(3.0)),
                Op::Const(Value::Float(zero)),
                Op::Div(Pair::VectorFloat),
                Op::Retn,
            ])
            .unwrap_err();
            assert!(err.what.contains("-644"), "{err}");
        }

        let stack = run_ops(vec![
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Float(f32::NAN)),
            Op::Div(Pair::FloatFloat),
            Op::Const(Value::Float(f32::NAN)),
            Op::Const(Value::Float(1.0)),
            Op::Const(Value::Float(2.0)),
            Op::Const(Value::Float(3.0)),
            Op::Div(Pair::FloatVector),
            Op::Retn,
        ])
        .unwrap();
        assert!(stack[0].float().unwrap().is_nan());
        assert!(stack[1].float().unwrap().is_nan());
        assert!(stack[2].float().unwrap().is_nan());
        assert!(stack[3].float().unwrap().is_nan());
    }

    /// Shift, bitwise, logical, and unary integer/float operations match `RunScriptChunk`:
    /// `SHLEFT` (`0x00A31266`), `SHRIGHT` (`0x00A312BB..0x00A312D1`), `USHRIGHT` (`0x00A3131C` signed `SAR`),
    /// `INCOR` (`0x00A30FE6`), `EXCOR` (`0x00A3103B`), `BOOLAND` (`0x00A31090`), `COMP` (`0x00A31774`),
    /// `NOT` (`0x00A317A8..0x00A317B1`), `LOGAND` (`0x00A30E80`), `LOGOR` (`0x00A30EF3`), and `NEG` (`0x00A316FF`, `0x00A31739`).
    #[test]
    fn shift_and_bitwise_and_logical_ops_match_exe() {
        let stack = run_ops(vec![
            // SHLEFT masks count to 5 bits (`shl eax, cl`).
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(33)),
            Op::ShLeft,
            // SHRIGHT of negative rounds toward zero (`neg; sar; neg`), USHRIGHT keeps sign (`sar`).
            Op::Const(Value::Int(-9)),
            Op::Const(Value::Int(2)),
            Op::ShRight,
            Op::Const(Value::Int(-9)),
            Op::Const(Value::Int(2)),
            Op::UShRight,
            // Bitwise OR, XOR, AND, COMP (~x).
            Op::Const(Value::Int(0b1100)),
            Op::Const(Value::Int(0b1010)),
            Op::IncOr,
            Op::Const(Value::Int(0b1100)),
            Op::Const(Value::Int(0b1010)),
            Op::ExcOr,
            Op::Const(Value::Int(0b1100)),
            Op::Const(Value::Int(0b1010)),
            Op::BoolAnd,
            Op::Const(Value::Int(0)),
            Op::Comp,
            // Logical AND, OR, NOT normalize non-zero ints to 0/1.
            Op::Const(Value::Int(-5)),
            Op::Const(Value::Int(7)),
            Op::LogAnd,
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(-3)),
            Op::LogOr,
            Op::Const(Value::Int(42)),
            Op::Not,
            Op::Const(Value::Int(0)),
            Op::Not,
            // Unary NEG of int (wrapping i32::MIN) and float (-0.0).
            Op::Const(Value::Int(i32::MIN)),
            Op::Neg(Kind::Int),
            Op::Const(Value::Float(2.5)),
            Op::Neg(Kind::Float),
            Op::Retn,
        ])
        .unwrap();
        assert_eq!(
            stack,
            [
                Value::Int(2),
                Value::Int(-2),
                Value::Int(-3),
                Value::Int(0b1110),
                Value::Int(0b0110),
                Value::Int(0b1000),
                Value::Int(-1),
                Value::Int(1),
                Value::Int(1),
                Value::Int(0),
                Value::Int(1),
                Value::Int(i32::MIN),
                Value::Float(-2.5),
            ]
        );
    }

    /// `STORE_STATE` (`0x00A317E2`), `SaveStack` (`0x00A2FB90..0x00A2FCFD`), `StackPopCommand` (`0x00A2FD10`),
    /// `RunScriptSituation` (`0x00A320B0`), and `WAITFOR` (`0x00A31AF4`):
    /// - `bp == 0 && sp == 0` saves all globals and all locals (`0x00A2FBC5`);
    /// - nonzero `bp` and `sp` slice exact global and local cell counts;
    /// - stack cells are copied at `stack_pop_command` time, not `STORE_STATE` time;
    /// - `WAITFOR` sets `delayed`, truncating the stack to entry height on return (`0x00A31E25`).
    #[test]
    fn store_state_action_closures_globals_locals_and_wait_for() {
        // Case 1: nonzero bp/sp slices globals and locals, and sees edits made after STORE_STATE before pop.
        let mut m = Machine::default();
        let mut host = TestHost::default();
        let closure = [
            Op::CpTopBp { offset: -8, size: 4 },
            Op::Action { command: 1, args: 1 },
            Op::CpTopBp { offset: -4, size: 4 },
            Op::Action { command: 1, args: 1 },
            Op::Action { command: 1, args: 1 }, // consumes saved local
            Op::Retn,
        ];
        let closure_bytes: i32 = closure.iter().map(Op::encoded_size).sum::<u32>() as i32;
        let mut ops = vec![
            Op::Const(Value::Int(10)), // global 0 (bp - 8)
            Op::Const(Value::Int(20)), // global 1 (bp - 4)
            Op::SaveBp,
            Op::Const(Value::Int(100)), // local 0 (not saved when sp=4)
            Op::Const(Value::Int(200)), // local 1 (saved when sp=4)
            Op::StoreState {
                resume: 0x10,
                bp: 8,
                sp: 4,
            },
            Op::Jmp(6 + closure_bytes),
        ];
        ops.extend(closure);
        // Mutate global 1 after STORE_STATE; StackPopCommand must capture 21.
        ops.extend([Op::IncIBp(-4), Op::Action { command: 2, args: 0 }, Op::Retn]);
        m.run(&Arc::new(Script::assemble("closure", ops)), &mut host).unwrap();
        assert_eq!(host.out, []);
        let saved = host.saved.pop().unwrap();
        m.resume(saved, &mut host).unwrap();
        assert_eq!(host.out, [10, 21, 200]);

        // Case 2: bp=0, sp=0 saves entire globals + locals (`0x00A2FBC5`), and WAITFOR clears stack on delay.
        host.wait_succeeds = true;
        host.out.clear();
        let wait_body = [
            Op::CpTopBp { offset: -4, size: 4 },
            Op::Action { command: 1, args: 1 },
            Op::Action { command: 1, args: 1 },
            Op::Retn,
        ];
        let wait_bytes: i32 = wait_body.iter().map(Op::encoded_size).sum::<u32>() as i32;
        let mut ops_wait = vec![
            Op::Const(Value::Int(55)), // global
            Op::SaveBp,
            Op::Const(Value::Int(66)), // local
            Op::StoreState {
                resume: 0x10,
                bp: 0,
                sp: 0,
            },
            Op::Jmp(6 + wait_bytes),
        ];
        ops_wait.extend(wait_body);
        ops_wait.extend([Op::Const(Value::Float(1.25)), Op::WaitFor, Op::Retn]);
        m.run(&Arc::new(Script::assemble("waiter", ops_wait)), &mut host)
            .unwrap();
        assert!(m.stack().is_empty(), "delayed run leaves empty stack (0x00A31E25)");
        let (secs, wait_state) = host.waited.pop().unwrap();
        assert_eq!(secs, 1.25);
        m.resume(wait_state, &mut host).unwrap();
        assert_eq!(host.out, [55, 66]);
    }

    /// Instruction limit `0x20000` (`0x00A3029B..0x00A302A6`, error `-632` at `0x00A31B95`):
    /// `0x1FFFF` instructions succeed, `0x20000` fail at the `0x20000`th instruction,
    /// nested runs share the outermost budget (`0x00A31EDB`), and a subsequent top-level run resets it.
    #[test]
    fn instruction_limit_exhaustion_and_nested_budget_sharing() {
        let mut ops_ok = vec![Op::Nop; (BUDGET as usize) - 2];
        ops_ok.push(Op::Retn);
        assert!(run_ops(ops_ok).is_ok());

        let mut ops_fail = vec![Op::Nop; (BUDGET as usize) - 1];
        ops_fail.push(Op::Retn);
        let err = run_ops(ops_fail).unwrap_err();
        assert!(err.what.contains("-632"), "{err}");

        // Nested run consumes 0x10000 instructions, leaving fewer than 0x10000 for the caller.
        let mut inner_ops = vec![Op::Nop; 0x10000 - 1];
        inner_ops.push(Op::Retn);
        let mut host = TestHost::default();
        host.nested_scripts
            .insert("inner".into(), Arc::new(Script::assemble("inner", inner_ops)));

        let mut outer_ops = vec![
            Op::Const(Value::String(Arc::from("inner"))),
            Op::Action { command: 3, args: 1 },
        ];
        outer_ops.extend(vec![Op::Nop; 0x10000]);
        outer_ops.push(Op::Retn);

        let mut m = Machine::default();
        let err = m
            .run(&Arc::new(Script::assemble("outer", outer_ops)), &mut host)
            .unwrap_err();
        assert!(err.what.contains("-632"), "{err}");

        // Fresh outermost run starts with a clean instruction budget.
        assert!(run_ops(vec![Op::Const(Value::Int(7)), Op::Retn]).is_ok());
    }
}
