//! The script functions of items, by their numbers in script.ldf.

/// SetMaxInventorySize's most slots, `CMP ECX,0x7D` at 0x0066C3A0 (the least is 1, 0x0066C3AA).
pub(crate) const MAX_INVENTORY: i32 = 125;
