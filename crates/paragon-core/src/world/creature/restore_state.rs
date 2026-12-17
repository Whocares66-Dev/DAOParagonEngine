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
/// (`SetGroupId(0)`, vtable +0x170), and a character outside the pool becomes an ACTIVE follower (`SetFollowerState(id,
/// 1)`). For every creature its AI level is chosen (`UpdateAILevel` 0x006A53E0, vtable +0x154, called at 0x006A8B5D)
/// and its next animation is played again (`Play(GetNextAnimation(), 1.0, -2.0, 1)` at 0x006A8B85,
/// [`crate::animation::play::played`]: the body's next row, the pause for a creature with no body drawn, whose base
/// has played nothing; its root motion begun anew and its pair let go), then its cached IsHostile follows
/// (0x006A8BC8).
///
/// Left to the host, which is where Paragon keeps them: the party's selection refresh the player's character ends with
/// (`CCParty::OnSelectionChanged` 0x00637220, 0x006A8B4D: the selected flags (+0xB70) and the controlled creature are
/// read from [`selection`](crate::game::party::selection) here, never cached, and the camera's focus on a change of
/// control is the camera's, `camera.rs`). A hero outside the pool is made ACTIVE
/// where the exe's `IsInPartyPool` finds it outside (0x006A8B38); the hero has no such state here, as
/// `RemoveFromPartyPool` (0x0063B8B0) refuses it (0x0063B90E) and [`in_pool`] says so.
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
            items.extend(c.equipped.values().chain(c.weapon_sets.values()).copied());
        }
        for item in items {
            if let Some(data) = world.item_mut(item) {
                data.droppable = true;
            }
        }
        let mut game = crate::game::Game::bare(world);
        crate::game::party::membership::join_party_group(game.world, id);
        if !in_pool(game.world, id) {
            crate::game::party::membership::script_backend_set_follower_state(&mut game, id, ACTIVE);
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
