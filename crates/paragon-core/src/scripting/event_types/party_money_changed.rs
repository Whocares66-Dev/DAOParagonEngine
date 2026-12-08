//! script.ldf's `EVENT_TYPE_PARTY_MONEY_CHANGED`: a member's purse was written, queued to the module, whose script
//! tracks the new value (module_core.nss: `STATS_HandleMaxMoney`, `STATS_TrackMoneySpent`).

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// Its type number (0x63).
pub const KIND: i32 = 99;

/// The member's money, the Money record's +0x90 (`SetInteger(0, ..)` at 0x0062FF47 in `CCParty::UpdateMemberGuiStats`
/// 0x0062FD60).
pub const MONEY: Int = Int::at(0);

/// `CCParty::UpdateMemberGuiStats` (0x0062FD60, 0x0062FF2D..0x0062FF47): creator the module, then int 0; no target
/// field.
pub fn update_member_gui_stats(module: u32, money: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = module;
    e.data.set(MONEY, money);
    e
}
