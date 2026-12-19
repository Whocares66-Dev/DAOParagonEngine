//! `CCCreature::RestoreState`.

use crate::ai::ai_level::update_ai_level;
use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::in_pool;
use crate::world::World;

/// `CCCreature::RestoreState` (vtable +0x158, 0x006A8AC0), run after a creature's load from a template (`CCPlayer::
/// LoadCreatureFromTemplate` 0x0069D87B, `CCArea::CreateObjectFromTemplate` 0x0068631A) and after an area's restore of
/// its objects (`CCArea::RestoreStateOnObjects` 0x0067C120). For the player's character (CharType 1, byte +0x7D4: what
/// the hero maker 0x0069D910 sets, `SetIsPlayerCharacter` 0x0069E480): every item on it, worn and carried, becomes
/// droppable (`ItemLocation::MakeAllItemsDroppable` 0x007614B0, the item's byte +0x4B0 = 1), it takes the party's group
/// (`SetGroupId(0)`, vtable +0x170), and where there is a party, a character outside the pool becomes an ACTIVE
/// follower (`SetFollowerState(id, 1)`) and the party's selection observer runs (`CCParty::OnSelectionChanged`
/// 0x00637220, 0x006A8B4D). For every creature its AI level is chosen (`UpdateAILevel` 0x006A53E0, vtable +0x154,
/// called at 0x006A8B5D) and its next animation is played again (`Play(GetNextAnimation(), 1.0, -2.0, 1)` at
/// 0x006A8B85, [`crate::animation::play::played`]: the body's next row, the pause for a creature with no body drawn,
/// whose base has played nothing; its root motion begun anew and its pair let go), then its cached IsHostile follows
/// (0x006A8BC8).
///
/// The droppable sweep covers the equipment (+0xBE0) and the backpack (the Inventory's +0x8), not its plot items
/// (Inventory +0x18, a location of its own that 0x006A8AC0 never passes to `MakeAllItemsDroppable`).
pub fn restore_state(world: &mut World, tables: &dyn crate::world::game::Data, id: u32) {
    if world.is_hero(id) {
        let mut items: Vec<u32> = world
            .backpack(id)
            .iter()
            .copied()
            .filter(|&i| !world.item(i).is_some_and(|d| d.plot))
            .collect();
        if let Some(c) = world.holdings(id) {
            items.extend(c.equipped_items());
        }
        for item in items {
            if let Some(data) = world.item_mut(item) {
                data.droppable = true;
            }
        }
        let mut game = crate::game::Game::new(world, tables, None);
        crate::game::party::membership::join_party_group(game.world, id);
        if crate::game::party::membership::get_party(game.world).is_some() {
            if !in_pool(game.world, id) {
                crate::game::party::membership::script_backend_set_follower_state(&mut game, id, ACTIVE);
            }
            crate::game::party::selection::on_selection_changed(game.world);
        }
    }
    update_ai_level(world, id);
    let next = world.playing_rows(id).map_or(
        crate::animation::playing::PAUSE,
        crate::animation::playing::PlayingRows::next,
    );
    let fifth = crate::game::performing::BLEND_CODE_FIFTH;
    crate::animation::play::played(world, tables, id, next, 1.0, fifth, true);
    crate::game::combat::perception::cache_hostility(world, id);
}

#[cfg(test)]
mod tests {
    use super::restore_state;
    use crate::game::party::membership::{empty_for_load, in_pool};
    use crate::game::party::selection::SelectionChanged;
    use crate::tables::{background_defaults, column_hash};
    use crate::test_support::{Fixture, Strings, TableRows, world};
    use crate::world::properties::BASE;
    use crate::world::state::object::TlkString;

    #[test]
    fn restore_state_passes_tables_for_hero_pool_join_and_runs_selection_observer() {
        let (mut w, _) = world();
        let hero = w.hero();
        let party = w.party();
        empty_for_load(&mut w);
        w.get_mut(hero).unwrap().name = TlkString {
            strref: Some(50),
            text: None,
        };
        w.creature_data_mut(hero).identity.race = 1;
        w.store_property(hero, 27, BASE, 2.0);
        w.store_property(hero, 37, BASE, 1.0);
        let tables = Fixture::default()
            .tables(TableRows::default().int_hashed(background_defaults::ID, column_hash("LastName") as i32, 1_201, 77))
            .strings(Strings::default().string(50, "Aedan").string(77, "Cousland"));

        w.forget_told::<SelectionChanged>();
        restore_state(&mut w, &tables, hero);
        assert!(in_pool(&w, hero));
        assert_eq!(w.party_state().names.first, "Aedan");
        assert_eq!(w.party_state().names.last, "Cousland");
        assert!(!w.told::<SelectionChanged>().is_empty());

        // Hero already in pool still fires `CCParty::OnSelectionChanged` (0x006A8B4D).
        w.forget_told::<SelectionChanged>();
        restore_state(&mut w, &tables, hero);
        assert_eq!(w.told::<SelectionChanged>(), [SelectionChanged { controlled: hero }]);

        // With no party object, neither pool join nor `OnSelectionChanged` runs.
        w.destroy(party);
        w.forget_told::<SelectionChanged>();
        restore_state(&mut w, &tables, hero);
        assert!(w.told::<SelectionChanged>().is_empty());
    }
}
