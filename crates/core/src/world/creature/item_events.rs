//! `CCCreature::OnItemAdded` and `OnItemRemoved`: whether each raises its event.

use crate::world::state::object::ObjectType;

/// Whether a holder's removing an item tells the holder INVENTORY_REMOVED. `CCCreature::OnItemRemoved` (0x006A2FA0, the
/// holder's override of `ItemPossessor::OnItemRemoved` 0x007633C0, which `ItemLocation::Remove` 0x007619E0 calls on the owner
/// and which raises the event, 0x00763240) sets the item flag 0x2 (no inventory events) for the base call only when the
/// party exists (`GetParty` 0x006A2CC0, the JZ at 0x006A2FD4) and the creature is not in it (`IsInParty` 0x00631830, the JNZ
/// at 0x006A2FF2): a creature outside the active party, a companion left at camp too, is told nothing of what leaves its
/// equipment or pack, while with no party every creature is told. Any other holder (the party's pack, a placeable, a store)
/// raises it as before.
pub(crate) fn raises_item_removed(world: &crate::world::World, holder: u32) -> bool {
    !world.get(holder).is_some_and(|h| h.kind == ObjectType::Creature)
        || crate::game::party::membership::get_party(world).is_none()
        || crate::game::party::membership::in_party(world, holder)
}

/// Whether a holder's adding an item tells the holder INVENTORY_ADDED (the possessor's slot 7, `CCCreature::OnItemAdded`
/// 0x006A2EE0, its OR of 2 into the flags at 0x006A2F5B, put back at 0x006A2F7B, which `RaiseInventoryAddedEvent` 0x00763100 tests at 0x00763123):
/// a creature's own possessor raises it only with a party (`GetParty` 0x006A2CC0, the JZ at 0x006A2F14) that has the
/// creature active in it (`IsInParty` 0x00631830, the JZ at 0x006A2F32). A pool member's backpack is the party's, whose
/// possessor is `CCParty` (`CCParty::OnItemAdded` 0x006313A0, not this one), so an add into a member at camp is told as
/// any party add is; any other holder is told.
pub(crate) fn raises_item_added(world: &crate::world::World, holder: u32) -> bool {
    let possessor = world.pack_of(holder);
    possessor != holder
        || !world.get(holder).is_some_and(|h| h.kind == ObjectType::Creature)
        || crate::game::party::membership::is_active_party_member(world, holder)
}
