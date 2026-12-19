//! The party's membership and shared state as written to and restored from a save.

use super::{ACTIVE, LOCKED_ACTIVE, Membership, leader};
use crate::game::party::approval::{ApprovalRecord, approval_records};
use crate::game::party::selection::controlled;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// What `CCParty::WriteToSave` (0x006343A0) writes of the party itself into the save's party struct. The inventory's
/// part (the call through slot 0x68 of +0x20C at 0x006346A6) and the plot manager's (`PlotManager::WriteToSave`
/// 0x0075CE00 at 0x00634688) are their own functions'.
#[derive(Clone, Debug, PartialEq)]
pub struct PartyWritten {
    /// The pool list (0x3F4C), the creatures to write in its order: the active party (+0x234) as it stands, then the
    /// pool's (+0x244) that are not in the active party (`Core::VectorContains` at 0x0063457D); the hero in neither
    /// pass (0x006344A0, 0x00634553). The exe also passes over an id that names no object (0x006344D5, 0x006345B7),
    /// which the lists never hold here: a creature destroyed leaves them ([`remove_destroyed`](super::remove_destroyed)).
    pub pool: Vec<u32>,
    /// The leader (0x3F96, +0x1E8).
    pub leader: u32,
    /// The controlled creature (0x3F8E, `GetControlledCreatureId` 0x005D5CA0 at 0x0063463A): OBJECT_INVALID where none
    /// is, never the hero in its place.
    pub selected: u32,
    /// The lines seen in the game (0x4077, the vector at +0x2F4), in the order they were spoken (the loop at
    /// 0x00634700).
    pub seen_lines: Vec<u32>,
    /// AutoLevelDefault (0x3FA3, +0x84).
    pub auto_level_default: bool,
    /// QuickbarLocked (0x3FA4, +0x94).
    pub quickbar_locked: bool,
    /// HoldPositions (0x3FA5, +0xA4).
    pub hold_positions: bool,
    /// The run byte (0x3FA6, +0x4A8).
    pub run: bool,
    /// QuickbarExpandValue (0x3FB6, +0xB4).
    pub quickbar_expand: f32,
    /// The party picker's GUI status (0x3F92, +0x74).
    pub picker_gui_status: i32,
    /// The backpack location's sort (0x3FAB, slot 0x2C of the inventory's +8 location at 0x00634871).
    pub backpack_sort: i32,
    /// The approval list (0x3F93, +0x300) in its order, each record's follower (0x3F94), approval (0x3F95) and
    /// description (0x3FA9).
    pub approval: Vec<ApprovalRecord>,
    /// The stored items (0x3FA0, the map at +0x434) in the map's key order: the item (0x3F9C) and its owner, slot and
    /// weapon set (0x3F9D to 0x3F9F).
    pub stored_items: Vec<(u32, crate::game::party::stored_items::StoredItem)>,
    /// The new-item list (0x3FA2, each id 0x3FA1): the backpack location's items (inventory +8) whose newly-acquired
    /// byte (+0x620) is set, in the location's order (0x00634BAE), then the second location's (+0x18, the plot items)
    /// the same way (0x00634C70).
    pub new_items: Vec<u32>,
}

/// `CCParty::WriteToSave` (0x006343A0): the party as the save's party struct takes it ([`PartyWritten`]). The
/// selection, the lists as lists, the records (each creature's own save carries its record), the timers and the
/// formation's side are not written.
pub fn write_to_save(world: &World) -> PartyWritten {
    let hero = world.hero();
    let m = &world.party_state().membership;
    let pool: Vec<u32> = m
        .active
        .iter()
        .chain(m.pool.iter().filter(|p| !m.active.contains(p)))
        .copied()
        .filter(|&o| o != hero)
        .collect();
    let newly_acquired = |plot: bool| {
        world
            .backpack(world.party())
            .iter()
            .copied()
            .filter(move |&i| world.item(i).is_some_and(|d| d.plot == plot && d.newly_acquired))
    };
    PartyWritten {
        pool,
        leader: leader(world.party_state()),
        selected: controlled(world.party_state()),
        seen_lines: world.conversation_state().lines_spoken.clone(),
        auto_level_default: world.party_state().auto_level_default,
        quickbar_locked: world.party_state().quickbar_locked,
        hold_positions: world.party_state().hold,
        run: world.party_state().run,
        quickbar_expand: world.party_state().quickbar_expand,
        picker_gui_status: world.interface().party_picker,
        backpack_sort: world.party_state().backpack_sort,
        approval: approval_records(world).to_vec(),
        stored_items: world.party_state().stored_items.iter().map(|(&i, s)| (i, *s)).collect(),
        new_items: newly_acquired(false).chain(newly_acquired(true)).collect(),
    }
}

/// `CCCreature::LoadFromStruct` (0x006BE980): whether a creature a save's load restores is active. The common read
/// gives it its saved SavegameObjectActive first (`CCObject::LoadFromStruct` 0x00698ED0, the byte +0x2C5 at
/// 0x006990B9), then the creature's read of SavegamePartyMembers (0x3F4B) writes that byte 1 for a follower saved
/// ACTIVE or LOCKED_ACTIVE (0x006BEA63 `CMP BL,0x1`, 0x006BEA68 `CMP BL,0x7`, the store at 0x006BEA6D), whatever Active
/// it was saved with: a member of the active party always comes back in play. Any other state, or none (0), leaves the
/// saved flag.
pub fn load_from_struct_active(saved_active: bool, follower_state: i32) -> bool {
    saved_active || matches!(follower_state, ACTIVE | LOCKED_ACTIVE)
}

/// The party a load starts from (`CreateParty` at the load's step 10, before the hero's load at step 11): nobody in it,
/// no leader, nothing selected, so each creature the load reads joins by its saved state in the file's order, the hero
/// first.
pub fn empty_for_load(world: &mut World) {
    world.party_state_mut().membership = Membership::default();
    world.party_state_mut().selection = Default::default();
    world.party_state_mut().leader = OBJECT_INVALID;
}
