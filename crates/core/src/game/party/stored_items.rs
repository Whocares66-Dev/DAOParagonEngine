//! `PartyStoredItem`: where the party's stored items came from.

use crate::world::World;

/// Where a stored item came from (`PartyStoredItem`; the save's PTIT: owner, slot, weapon set), to be put back there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoredItem {
    pub owner: u32,
    pub slot: u32,
    pub weapon_set: u32,
}

/// An item forgotten by the party (`CCParty::ForgetStoredItem` 0x00636250): its entry in the stored-items map erased if
/// it has one.
pub fn forget_stored_item(world: &mut World, item: u32) {
    world.party_state.stored_items.remove(&item);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::party::tests_support::party_of_three;

    /// A forgotten item is no longer stored; one never stored changes nothing (0x00636250).
    #[test]
    fn a_forgotten_item_is_no_longer_stored() {
        let (mut w, _, a, _) = party_of_three();
        w.party_state.stored_items.insert(
            5,
            StoredItem {
                owner: a,
                slot: 1,
                weapon_set: 0,
            },
        );
        forget_stored_item(&mut w, 9);
        assert_eq!(w.party_state.stored_items.len(), 1);
        forget_stored_item(&mut w, 5);
        assert!(w.party_state.stored_items.is_empty());
    }
}
