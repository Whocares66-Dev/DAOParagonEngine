//! The script commands' handlers that open the game's screens (SetGameMode, the cutscene, the start menu, the
//! inventory, the party picker, the store, the death screen), each a slot of the exe's `CVirtualMachineCommands` table.

mod cinematics;
mod hints;
mod mode;
mod panels;

#[cfg(test)]
mod tests;
