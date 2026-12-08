//! The instructions and the machine that runs them.

use std::fmt;

use crate::scripting::value::{OBJECT_INVALID, Value};

mod bytecode;
mod execution;
mod frames;
mod operators;
mod stack;

pub use bytecode::{Instruction, Op, Pair, Script};
pub use frames::SavedState;

use frames::StoredState;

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

#[cfg(test)]
mod tests;
