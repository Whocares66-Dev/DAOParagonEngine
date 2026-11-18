//! `CCParty::RebuildBar`: the party bar's slots as the interface reads them.

use crate::game::party::membership::members;
use crate::game::party::selection::selection;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::creature::pickable::is_pickable;
use crate::world::state::object::ObjectType;

/// The party bar's slots (CCParty+0xC8, built by 0x00635B60): the active party in its order, the first four (the four-entry
/// arrays made at 0x00635B8F, the walk's `CMP dword ptr [ESP + 0x14], 0x4` at 0x00635CB7).
pub(super) const BAR_SLOTS: usize = 4;

/// The party bar as the GUI's `Party.*` tokens read it (`CCParty::RebuildBar` 0x00635B60).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyBar {
    /// `Party.Members`: the first four of the active party that exist and are no summoned creature, in the party's order
    /// (slots +0xC8; the empty slots read -1 and are not listed).
    pub members: Vec<u32>,
    /// Each slot's summon (+0x100, stored at 0x00635F2E), slot for slot with `members`: the member's `SummonedCreatureID`
    /// (+0x614, read at 0x00635DAC), `OBJECT_INVALID` (the attribute's -1) for a member with none.
    pub summons: Vec<u32>,
    /// `Party.SelectableMemberCount` (+0x154, set at 0x00635F70): the walked members that exist, are pickable
    /// ([`is_pickable`], vslot 0x190 at 0x00635D09) and are not dead (vslot 0x1D0 answering 0, 0x00635D1D). It is counted
    /// before the summoned skip (0x00635D28), so a summoned creature walked counts though it has no slot. A member of the
    /// party is always pickable (its in-party byte, +0x4F8), so in effect the living count.
    pub selectable: usize,
    /// `Party.SelectedCount` (+0x164, 0x00635EDF-0x00635EE6): the bar's slots whose member is in the selection (+0x184), and
    /// the slots whose summon is. The exe's member flag tests the selection against slot k of the bar the last rebuild
    /// stored (`GetAddress_0xC` of +0xC8 at 0x00635DDC, read before the new slots are set at 0x00635F18), not the member it
    /// has just put there (the summon's flag does test the new summon, 0x00635E62). A reorder within the four keeps the
    /// count. Only a rebuild that changes which ids are on the bar (a join or leave, `RefreshPoolMemberState` 0x006BBCB0)
    /// can count differently, and only until the next rebuild. Paragon builds the bar as it is read, keeping no earlier
    /// bar, so it counts the current slots.
    pub selected: usize,
}

/// `CCParty::RebuildBar` (0x00635B60), the bar of the active party (+0x238): the walk stops once four slots are filled
/// (0x00635CBC); a member with no creature is skipped (0x00635CF9) and takes no slot; one that is a summoned creature (its
/// `IsSummonedCreature` byte, +0x604+0xC, 0x00635D32) is counted where selectable but takes no slot either: it is on the
/// bar as its summoner's slot's summon. Not kept: the stored bar the member's selected flag reads (0x00635DDC, see
/// [`PartyBar::selected`]) and the per-slot flag arrays (+0xE4, +0x11C), which the GUI has from the selection itself.
pub fn party_bar(world: &World) -> PartyBar {
    use crate::game::creature_update::{IS_SUMMONED_CREATURE, SUMMONED_CREATURE_ID};
    let selection = selection(world);
    let mut bar = PartyBar::default();
    for id in members(world) {
        if bar.members.len() == BAR_SLOTS {
            break;
        }
        let Some(creature) = world.get(id).filter(|o| o.kind == ObjectType::Creature) else {
            continue;
        };
        if is_pickable(world, id) && !world.creature_dead(id) {
            bar.selectable += 1;
        }
        if creature.state.get(IS_SUMMONED_CREATURE).is_some_and(|&s| s != 0) {
            continue;
        }
        // The attribute is -1 until `RefreshPoolMemberState` finds a link (`PUSH -1` at 0x006BBED1).
        let summon = creature
            .state
            .get(SUMMONED_CREATURE_ID)
            .map_or(OBJECT_INVALID, |&s| s as u32);
        bar.selected += usize::from(selection.contains(&id)) + usize::from(selection.contains(&summon));
        bar.members.push(id);
        bar.summons.push(summon);
    }
    bar
}

impl PartyBar {
    /// The party's +0x100 as `RebuildBar` stores it (0x00635F2E): a four-entry array made all -1 (0x00635C27), each filled
    /// slot's summon written over its -1 (0x00635DB1), so the slots past the members, and a member with no summon, read
    /// `OBJECT_INVALID`.
    pub fn summon_slots(&self) -> [u32; BAR_SLOTS] {
        let mut slots = [OBJECT_INVALID; BAR_SLOTS];
        for (slot, &summon) in slots.iter_mut().zip(&self.summons) {
            *slot = summon;
        }
        slots
    }
}
