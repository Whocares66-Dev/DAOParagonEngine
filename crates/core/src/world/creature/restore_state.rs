//! `CCCreature::RestoreState`.

use crate::ai::ai_level::update_ai_level;
use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::in_pool;
use crate::scripting::functions::Functions;
use crate::world::World;

/// `CCCreature::RestoreState` (vtable +0x158, 0x006A8AC0), run after a creature's load from a template (`CCPlayer::
/// LoadCreatureFromTemplate` 0x0069D87B, `CCArea::CreateObjectFromTemplate` 0x0068631A) and after an area's restore of its
/// objects (`CCArea::RestoreStateOnObjects` 0x0067C120). For the player's character (CharType 1, byte +0x7D4: what the hero
/// maker 0x0069D910 sets, `SetIsPlayerCharacter` 0x0069E480): every item on it, worn and carried, becomes droppable
/// (`ItemLocation::MakeAllItemsDroppable` 0x007614B0, the item's byte +0x4B0 = 1), it takes the party's group
/// (`SetGroupId(0)`, vtable +0x170), and a character outside the pool becomes an ACTIVE follower
/// (`SetFollowerState(id, 1)`). For every creature its AI level is chosen (`UpdateAILevel` 0x006A53E0, vtable +0x154, called at 0x006A8B5D) and
/// its cached IsHostile follows (0x006A8BC8).
///
/// Left to the host, which is where Paragon keeps them: the party's selection refresh the player's character ends with
/// (`CCParty::OnSelectionChanged` 0x00637220, 0x006A8B4D: the selected flags (+0xB70) and the controlled creature are read from
/// [`selection`] here, never cached, and the camera's focus on a change of control is the camera's, `camera.rs`), and the
/// animation the exe replays (`CCCreature::Play` of `GetNextAnimation` with blend -1.0, 0x006A8B85), which the creature's
/// own animation state holds. A hero outside the pool is made ACTIVE where the exe's `IsInPartyPool` finds it outside
/// (0x006A8B38); the hero has no such state here, as `RemoveFromPartyPool` (0x0063B8B0) refuses it (0x0063B90E) and
/// [`in_pool`] says so.
///
/// The droppable sweep covers the equipment (+0xBE0) and the backpack (the Inventory's +0x8), not its plot items
/// (Inventory +0x18, a location of its own that 0x006A8AC0 never passes to `MakeAllItemsDroppable`).
pub fn restore_state(world: &mut World, id: u32) {
    if world.is_hero(id) {
        let mut items: Vec<u32> = world
            .backpack(id)
            .iter()
            .copied()
            .filter(|&i| !world.get(i).and_then(|o| o.item.as_ref()).is_some_and(|d| d.plot))
            .collect();
        if let Some(c) = world.get(id) {
            items.extend(c.equipped.values().chain(c.weapon_sets.values()).copied());
        }
        for item in items {
            if let Some(data) = world.get_mut(item).and_then(|o| o.item.as_mut()) {
                data.droppable = true;
            }
        }
        let mut f = Functions::new(world);
        f.join_party_group(id);
        if !in_pool(f.world, id) {
            f.set_follower_state(id, ACTIVE);
        }
    }
    update_ai_level(world, id);
    crate::game::combat::perception::cache_hostility(world, id);
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::math::Vec3;
    use crate::test_support::world;

    /// `CCCreature::RestoreState` 0x006A8AC0: the player's character's equipment (+0xBE0) and backpack (Inventory +0x8) are made
    /// droppable, not its plot items (Inventory +0x18, never passed to `MakeAllItemsDroppable`: 0x006A8AF5); and every
    /// creature has its AI level chosen (`UpdateAILevel`, vtable +0x154, 0x006A8B5D): the party member's is a live one.
    #[test]
    fn restore_state_0x006a8ac0_leaves_plot_items_and_chooses_the_ai_level() {
        let (mut w, area) = world();
        let hero = w.hero();
        let item = |w: &mut crate::world::World, plot: bool| {
            let id = w.add(
                crate::world::state::object::ObjectType::Item,
                "i",
                "i",
                area,
                Vec3::ZERO,
            );
            let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: 1,
                stack: 1,
                ..Default::default()
            });
            data.plot = plot;
            data.droppable = false;
            data.owner = hero;
            w.get_mut(id).unwrap().item = Some(data);
            let pack = w.pack_of(hero);
            w.get_mut(pack).unwrap().inventory.push(id);
            id
        };
        let (packed, plot) = (item(&mut w, false), item(&mut w, true));
        crate::world::creature::restore_state::restore_state(&mut w, hero);
        let droppable = |w: &crate::world::World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().droppable;
        assert!(droppable(&w, packed));
        assert!(!droppable(&w, plot), "a plot item is no part of the backpack's sweep");
        assert!(
            crate::ai::ai_level::ai_level(&w, hero) >= 0,
            "UpdateAILevel ran for the player's character"
        );
    }
}
