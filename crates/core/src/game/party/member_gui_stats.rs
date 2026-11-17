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
    event.ints = vec![world.money(member)];
    let at = world.now;
    world.queue_delayed(crate::scripting::events::Queued {
        at,
        event,
        script: None,
    });
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;

    /// `CCParty::UpdateMemberGuiStats` 0x0062FD60, 0x0062FE98 and 0x0062FEBB: the Money attribute's change byte, set by any
    /// write (a write of the same value too), queues EVENT_TYPE_PARTY_MONEY_CHANGED once per pass however many members are
    /// walked; a pass with no write queues none.
    #[test]
    fn update_member_gui_stats_0x0062fd60_announces_the_purse_on_a_write_once_per_pass() {
        use crate::game::party::member_gui_stats::PARTY_MONEY_CHANGED;
        use crate::gui::quickbar::update_quickbars;
        let (mut w, members) = party_of(2, Vec3::ZERO);
        assert_eq!(members.len(), 2);
        let money_events = |w: &mut crate::world::World| {
            std::iter::from_fn(|| w.next_due_to())
                .filter(|(_, q)| q.event.kind == PARTY_MONEY_CHANGED)
                .map(|(_, q)| q.event.ints)
                .collect::<Vec<_>>()
        };
        // The joins wrote the purse (each `JoinPartyInventory` 0x006A8C10 adds its creature's money): the first pass tells
        // of that, the next of nothing.
        update_quickbars(&mut Functions::new(&mut w));
        money_events(&mut w);
        update_quickbars(&mut Functions::new(&mut w));
        assert!(money_events(&mut w).is_empty());
        let party = w.party();
        w.set_money(party, 0);
        update_quickbars(&mut Functions::new(&mut w));
        assert_eq!(money_events(&mut w), [vec![0]]);
        update_quickbars(&mut Functions::new(&mut w));
        assert!(money_events(&mut w).is_empty());
    }
}
