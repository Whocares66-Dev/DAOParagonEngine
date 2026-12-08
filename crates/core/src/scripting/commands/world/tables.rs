//! The 2DA script commands' handlers (GetM2DARows, GetM2DARowIdFromRowIndex, GetHashedM2DAInt), each a slot of the
//! exe's `CVirtualMachineCommands` table.

mod hashed;
mod rows;

#[cfg(test)]
mod tests;
