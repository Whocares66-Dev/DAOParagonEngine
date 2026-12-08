//! script.ldf's `EVENT_TYPE_INVENTORY_FULL`: an item add filled the party's backpack, delivered at once to the module
//! at the party's next plan.

use crate::scripting::events::EventData;

/// Its type number (0x55).
pub const KIND: i32 = 85;

/// `CCParty::Update` (0x00630F60, 0x00631065..0x0063106C): creator the module, no slot, no target field (the module's
/// handler sets none).
pub fn party_update(module: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = module;
    e
}
