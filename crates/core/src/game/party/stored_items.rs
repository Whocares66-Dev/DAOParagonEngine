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
    world.party_state_mut().stored_items.remove(&item);
}
