//! Run decoded instructions, tracking the shared instruction and call limits.

use std::sync::Arc;

use super::bytecode::DecodedInstruction;
use super::operators::{Arith, shift_right};
use super::{Error, Host, Machine, Op, SavedState, Script, StoredState};
use crate::scripting::value::{Engine, Kind, OBJECT_INVALID, Value, element_kind};

/// How many instructions the outermost run and every run nested in it may count together: the exe's loop adds one to
/// the machine's count before each instruction and fails the run when the count has reached 0x20000 (`ADD [ESI+0x60],1;
/// CMP [ESI+0x60],0x20000; JGE 0x00A31B95` at 0x00A3029B, the code -632), so 0x1FFFF instructions run.
pub(super) const BUDGET: u64 = 0x20000;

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
    struct Guard {
        depth: u32,
        returns: usize,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            NESTED.set(self.depth);
            RETURNS.set(self.returns);
        }
    }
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
    let _guard = Guard { depth, returns };
    run()
}

/// The highest array index the exe's element reads and writes take (an unsigned `cmp 0x400`,
/// 0x00A2F8C8): beyond it, or negative, the script fails (-649).
const ARRAY_INDEX_MAX: i32 = 1024;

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
        self.run_as(script, &script.name, host)
    }

    /// Runs `script` under `name` (preserving the caller's casing for `GetCurrentScriptName` and
    /// `GetCurrentScriptResource`, as `LoadScript` stores `*scriptName` at 0x00A2DC10) until it returns from its
    /// outermost call or stops via `Op::AbortScript`.
    pub fn run_as(&mut self, script: &Arc<Script>, name: &str, host: &mut dyn Host) -> Result<(), Error> {
        self.stack.clear();
        self.bp = 0;
        self.calls.clear();
        self.delayed = false;
        let mut unbalanced = false;
        let result = nested(name, || {
            // The -1 that ends the run is a return address like any other, pushed with no test (0x00A31D66).
            let base_returns = RETURNS.get();
            RETURNS.set(base_returns + 1);
            let res = self.execute(script, name, 0, host);
            unbalanced = RETURNS.get() != base_returns;
            res
        });
        self.run_loaded_script(0, 0, &result, unbalanced); // 0x00A31FAE, RunScript's call
        result
    }

    /// What `RunLoadedScript` (0x00A31D00) does once the chunk has run, with the stack's size as the run began
    /// (`entry_len`, 0x00A31D34): where the run failed (a negative result, 0x00A31DA8), left the return stack
    /// unbalanced (`balancedRun == 1 && levelBaseDepth != returnDepth`, 0x00A31DB9..0x00A31DBF — triggered by
    /// `Op::AbortScript` 0x35 returning 0 without popping the -1 sentinel), or its delay flag was cleared (0x00A31E25),
    /// the stack goes back to its size at the start (0x00A31DFA..0x00A31E12, 0x00A31E2C..0x00A31E42, which write the
    /// stack's count and the return depth at +0x1750 and nothing else). The exe does not write the base pointer there;
    /// this machine also puts it back (`entry_bp`), which nothing can tell apart while each run has a machine of its
    /// own: the next run begins with its own base. The failure itself is the `Error` the run returns, which the caller
    /// logs, where the exe tells the implementer (slot 0x10, 0x00A31DF8). The pair at +0x58/+0x5C that
    /// `RunLoadedScript` zeroes (0x00A31D53, 0x00A31D56) is `RunScript`'s to fill (0x00A3202F), and
    /// [`Machine::return_integer`] reads it off the stack.
    pub(super) fn run_loaded_script(
        &mut self,
        entry_len: usize,
        entry_bp: usize,
        result: &Result<(), Error>,
        unbalanced: bool,
    ) {
        if result.is_err() || self.delayed || unbalanced {
            self.stack.truncate(entry_len);
            self.bp = entry_bp;
        }
    }

    /// Runs a delayed action in the frame its `STORE_STATE` saved.
    pub fn resume(&mut self, saved: SavedState, host: &mut dyn Host) -> Result<(), Error> {
        self.bp = saved.bp;
        self.stack = saved.stack;
        self.calls = saved.calls;
        self.delayed = false;
        let script = saved.script;
        let (entry_len, entry_bp) = (self.stack.len(), self.bp);
        let mut unbalanced = false;
        let result = nested(&script.name, || {
            // `RunScriptSituation` 0x00A320B0 begins a new instruction count (0x00A32114) and takes the state's return
            // addresses for the machine's (0x00A32146), the -1 of the run the state was cut from among them.
            SPENT.set(0);
            RETURNS.set(self.calls.len() + 1);
            let res = self.execute(&script, &script.name, saved.resume, host);
            unbalanced = RETURNS.get() != 0;
            res
        });
        self.run_loaded_script(entry_len, entry_bp, &result, unbalanced); // 0x00A321ED, RunScriptSituation's call
        result
    }

    fn execute(&mut self, script: &Arc<Script>, name: &str, mut at: usize, host: &mut dyn Host) -> Result<(), Error> {
        self.script.clear();
        self.script.push_str(name);
        let mut spent = SPENT.get();
        loop {
            let Some(instruction) = script.code.get(at) else {
                SPENT.set(spent);
                return Err(self.fail(script.code.last().map_or(0, |c| c.offset), "ran off the end"));
            };
            // One count for the outermost run and all inside it, added before the instruction and tested at once
            // (0x00A3029B): the instruction that brings it to the limit is not run. A nested run that ends so leaves
            // the count there, and the run that started it fails at its own next instruction.
            spent += 1;
            if spent >= BUDGET {
                SPENT.set(spent);
                return Err(self.fail(instruction.offset, "out of instructions (a loop?) (-632)"));
            }
            match self.step(script, at + 1, instruction, &mut spent, host) {
                Ok(Some(next)) => at = next,
                Ok(None) => {
                    SPENT.set(spent);
                    return Ok(());
                }
                Err(what) => {
                    SPENT.set(spent);
                    return Err(self.fail(instruction.offset, what));
                }
            }
        }
    }

    fn fail(&self, offset: u32, what: impl Into<String>) -> Error {
        Error {
            script: self.script.clone(),
            offset,
            what: what.into(),
        }
    }

    /// One instruction: the next to run, or None when the outermost call has returned.
    fn step(
        &mut self,
        script: &Arc<Script>,
        next: usize,
        instruction: &DecodedInstruction,
        spent: &mut u64,
        host: &mut dyn Host,
    ) -> Result<Option<usize>, String> {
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
            // The compiler's OBJECT_SELF (CONST of type 6, operand 0, 0x00A301B0 case 4): the run's own object where the
            // run was given it as valid (`selfValid[nestingLevel] == 1`, [`Machine::self_valid`]), else -1 whatever
            // the id. The decoder turns operand 0 into `Op::SelfObject` and any other type-6 constant operand into
            // `Op::Const(Value::Object(OBJECT_INVALID))`.
            Op::SelfObject => {
                let own = if self.self_valid() { self.caller } else { OBJECT_INVALID };
                self.stack.push(Value::Object(own));
            }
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
            Op::Mod => self.remainder()?,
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
            Op::Jmp(by) => return instruction.target(*by).map(Some),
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
                return instruction.target(*by).map(Some);
            }
            Op::Jz(by) => {
                if self.pop_int()? == 0 {
                    return instruction.target(*by).map(Some);
                }
            }
            Op::Jnz(by) => {
                if self.pop_int()? != 0 {
                    return instruction.target(*by).map(Some);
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
                let resume = instruction.target(i32::from(*resume))?;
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
                // The implementer took the frame (0x00A31AF4 clears the byte at +0x1758): the run keeps nothing on the
                // stack. Refused, the frame is deleted and the run goes on (0x00A31A07's `delete`).
                self.delayed |= host.wait_for(seconds, state);
                *spent = SPENT.get();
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
                    .ok_or("an array store past the stack")?;
                match self.stack.get(at) {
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
                    // The element is written into the vector every copy of the array shares (the cell's `ScriptArray`
                    // points at the one `ScriptArrayRef`, 0x00A2D260): a script reads it through any of them.
                    Some(Value::Array(tag, elements)) => {
                        if let Some(kind) = element_kind(*tag)
                            && kind.byte() == value.type_byte()
                        {
                            elements.store_with_gap(index, value.clone(), || match kind {
                                Kind::Object => Value::Object(0),
                                _ => kind.default_value(),
                            });
                        }
                    }
                    Some(v) => return Err(format!("an array wanted, {v:?} found")),
                    // The slot counted was the index's own, which the pop has just taken: the store answers 1 at once
                    // (`arrayIndex == sp`, 0x00A2EC20), nothing stored and the value left on the stack.
                    None => {}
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
                // The read pushes a cell of the element type (`PushCell`, `SetCellType` 0x00A2D090) and fills it only
                // where its switch has a case. `ScriptArray::ElementType` (0x00A2D010) answers a tag outside its groups
                // as it stands, so an array tagged 0x45 to 0x4F reads as that tag's empty cell. The slot counted may be
                // the index's own, which the pop has just cleared (`ClearCell` 0x00A2F300 sets its tag to 0): the read
                // then pushes a cell of tag 0 and goes on.
                let element = match self.stack.get(at) {
                    Some(Value::Array(tag, elements)) => elements
                        .get(index)
                        .or_else(|| element_kind(*tag).or(Kind::of(*tag)).map(Kind::default_value)),
                    Some(v) => return Err(format!("an array wanted, {v:?} found")),
                    None => Some(Value::Engine(Engine::null(0))),
                };
                self.stack
                    .push(element.ok_or_else(|| format!("array element {index} is not there"))?);
            }
            Op::AbortScript => return Ok(None),
        }
        Ok(Some(next))
    }
}
