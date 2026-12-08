//! Capture a suspended script's stack and return addresses.

use std::fmt;
use std::sync::Arc;

use super::{Machine, Script};
use crate::scripting::value::Value;

/// A delayed action's frame, as the command that takes the action makes it of the `STORE_STATE` before it
/// ([`Machine::stack_pop_command`]): run later by [`Machine::resume`].
#[derive(Clone)]
pub struct SavedState {
    pub script: Arc<Script>,
    pub(super) resume: usize,
    pub(super) stack: Vec<Value>,
    /// The first local cell, immediately after the saved globals.
    pub(super) bp: usize,
    /// The calls' returns as the frame was taken (`StackPopCommand` 0x00A2FD10 copies the depth at VM +0x1750 and the
    /// returns at +0x175C, 0x00A2FE07..0x00A2FE6E), which `RunScriptSituation` (0x00A320B0) puts back (0x00A32141..
    /// 0x00A3219D) and runs on without the -1 a fresh run pushes (`RunLoadedScript`'s `keep` 1, 0x00A321E8).
    pub(super) calls: Vec<usize>,
}

impl fmt::Debug for SavedState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (globals, locals) = self.stack.split_at(self.bp);
        f.debug_struct("SavedState")
            .field("script", &self.script)
            .field("resume", &self.resume)
            .field("globals", &globals)
            .field("locals", &locals)
            .field("calls", &self.calls)
            .finish()
    }
}

/// What the last `STORE_STATE` left on the machine for the command taking the action: the code it resumes at and its
/// two sizes (VM +0x195C, +0x1960, +0x1964, which `StackPopCommand` 0x00A2FD10 reads).
#[derive(Debug)]
pub(super) struct StoredState {
    pub(super) script: Arc<Script>,
    pub(super) resume: usize,
    pub(super) bp: i32,
    pub(super) sp: i32,
}

/// The most cells `SaveStack` keeps of the globals, and of the locals: its `cmp 0x10000` (0x00A2FBCD, 0x00A2FBEB).
const SAVED_CELLS_MAX: i32 = 0x10000;

impl Machine {
    /// `CVirtualMachineStack::SaveStack` (0x00A2FB90), as `StackPopCommand` (0x00A2FD10) calls it for `STORE_STATE`:
    /// the cells a delayed action keeps, `bp` bytes of the globals below the base pointer and `sp` bytes of the top of
    /// the stack, each counted in cells (`SAR 2`, 0x00A2FBA9). Both zero keeps the whole stack, the globals all below
    /// the base pointer and the locals all above it (0x00A2FBC5). Each count is held to 0 through [`SAVED_CELLS_MAX`]
    /// (0x00A2FBCD, 0x00A2FBEB) and the globals to those the base pointer has below it (0x00A2FBE5); the locals are
    /// not held to the stack (the exe copies from before its cells), so more than it has fails the script here.
    /// Each cell is copied as any cell is (`CopyCellValue` 0x00A2D610 to `CopyValue` 0x00A2D4E0): a string is its own
    /// copy, an array another reference to the same elements (`ScriptArray::ScriptArray_copy` 0x00A2D260), so the state
    /// and the script it was cut from hold one array.
    fn save_stack(&self, sp: i32, bp: i32) -> Result<(Vec<Value>, usize), String> {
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
        let locals_start = self
            .stack
            .len()
            .checked_sub(locals)
            .ok_or("STORE_STATE's locals past the stack")?;
        let globals_start = self.bp - globals;
        if locals_start == self.bp {
            return Ok((self.stack[globals_start..].to_vec(), globals));
        }
        let mut stack = Vec::with_capacity(globals + locals);
        stack.extend_from_slice(&self.stack[globals_start..self.bp]);
        stack.extend_from_slice(&self.stack[locals_start..]);
        Ok((stack, globals))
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
        let (stack, bp) = self.save_stack(stored.sp, stored.bp)?;
        Ok(SavedState {
            script: stored.script,
            resume: stored.resume,
            stack,
            bp,
            calls: self.calls.clone(),
        })
    }
}
