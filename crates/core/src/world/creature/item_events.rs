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

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::creature::tests_support::told_of_add;
    use crate::world::state::object::ObjectType;

    /// `CCCreature::OnItemRemoved` (0x006A2FA0): only the active party's members, and holders that are no creature, are told of
    /// an item leaving them.
    #[test]
    fn a_creature_outside_the_party_is_not_told_of_a_removal() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(super::raises_item_removed(&w, hero));
        assert!(!super::raises_item_removed(&w, stranger));
        assert!(super::raises_item_removed(&w, chest));
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0): a creature active in the party (`IsInParty` 0x00631830 nonzero, the JZ at
    /// 0x006A2F32 not taken) gets the base call (0x00763390) with the flags as they are, so the add is told.
    #[test]
    fn on_item_added_0x006a2ee0_tells_an_active_party_member() {
        let mut w = World::default();
        let hero = w.hero();
        assert!(super::raises_item_added(&w, hero));
        let (_, told) = told_of_add(&mut w, hero);
        assert!(!told.is_empty());
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0): a creature with its own inventory, not in the party, has the base call run
    /// under the flags | 0x2 (0x006A2F5B), which `RaiseInventoryAddedEvent` (0x00763100) tests at 0x00763123: told nothing.
    #[test]
    fn on_item_added_0x006a2ee0_tells_a_creature_outside_the_party_nothing() {
        let mut w = World::default();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        assert!(!super::raises_item_added(&w, stranger));
        let (_, told) = told_of_add(&mut w, stranger);
        assert!(told.is_empty());
    }

    /// A pool member's backpack is the party's (`pack_of`), whose possessor is `CCParty` (`CCParty::OnItemAdded` 0x006313A0),
    /// not the creature's 0x006A2EE0: an add into a member at camp (AVAILABLE, in the pool but not the active party) is told
    /// as any add to the party's pack is, to the controlled creature (0x00631415).
    #[test]
    fn on_item_added_0x006a2ee0_is_not_the_possessor_of_a_pool_member_at_camp() {
        let mut w = World::default();
        let controlled = crate::game::party::selection::controlled(&w);
        let member = w.add(ObjectType::Creature, "m", "m", w.module(), Vec3::ZERO);
        w.get_mut(member)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::AVAILABLE);
        assert!(!crate::game::party::membership::in_party(&w, member));
        assert!(super::raises_item_added(&w, member));
        let (item, told) = told_of_add(&mut w, member);
        assert_eq!(told, [controlled]);
        assert!(w.backpack(member).contains(&item));
    }
}
