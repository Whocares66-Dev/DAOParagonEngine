//! `CCParty::UpdateMemberGuiStats`: the purse's change and its event.

use crate::world::World;

/// script.ldf's `EVENT_TYPE_PARTY_MONEY_CHANGED`: module_core.nss tracks the new money value (`STATS_HandleMaxMoney`,
/// `STATS_TrackMoneySpent`) from the event's integer 0.
pub const PARTY_MONEY_CHANGED: i32 = 99;

/// Takes the change byte of a member's purse (`CCParty::UpdateMemberGuiStats` 0x0062FD60 at 0x0062FE98: the Money
/// attribute's +0x5C, tested and cleared): whether it was written since the pass last looked.
pub fn take_money_changed(world: &mut World, member: u32) -> bool {
    let purse = world.pack_of(member);
    world.party_state.money_changed.remove(&purse)
}

/// The money event of `CCParty::UpdateMemberGuiStats` (0x0062FD60, 0x0062FEEC onward): `EVENT_TYPE_PARTY_MONEY_CHANGED` (99)
/// queued to the module, created by it, with the member's purse as its integer 0 (the Money record's +0x90), as
/// `AddEventDeltaTime(0, 0, module, module, 10, event)` (the call at 0x0062FF57): a queued event, which waits for
/// `AIMaster::Update` (0x0064AF00), so money changed in a screen that pauses the game is told to the module's script once
/// the game runs again. The pass makes it once however many members have a change byte set (the once flag at 0x0062FEBB);
/// the caller keeps that flag.
pub fn announce_money(world: &mut World, member: u32) {
    let module = world.module();
    let mut event = crate::scripting::events::EventData::new(PARTY_MONEY_CHANGED);
    event.creator = module;
    event.target = module;
    event.data.set_ints(vec![world.money(member)]);
    let at = world.now;
    world.queue_delayed(crate::scripting::events::Queued {
        at,
        event,
        script: None,
    });
}
