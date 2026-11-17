//! The item and inventory script commands: the handlers' files, a family a file (the commands' table is scripting/commands/table.rs).

mod inventory;
mod item_properties;
#[cfg(test)]
pub(crate) mod item_props_tests_support;
mod properties;
#[cfg(test)]
pub(crate) mod store_tests_support;
mod stores;
