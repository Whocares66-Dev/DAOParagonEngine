//! `CCParty::RebuildBar`: the party bar's slots as the interface reads them.

use crate::game::party::membership::members_in_order;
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
    for id in members_in_order(world) {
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

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::membership::restore_follower_state;
    use crate::game::party::party_bar::party_bar;
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::test_support::creature;

    /// `CCParty::RebuildBar` 0x00635B60: the bar holds the first four of the active party (the walk stops once four slots are
    /// filled, 0x00635CBC); `Party.SelectableMemberCount` counts the living of those walked (0x00635D1D, set at 0x00635F70) and
    /// `Party.SelectedCount` the bar's slots that are selected (0x00635EDF), so a selected creature off the bar, or a dead
    /// member, is no part of either.
    #[test]
    fn rebuild_bar_0x00635b60_counts_the_bars_living_and_selected_members() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let bar = party_bar(&w);
        assert_eq!(
            bar.members.len(),
            4,
            "the hero and three followers; the fifth member has no slot"
        );
        assert_eq!(bar.members[0], hero);
        assert_eq!(bar.selectable, 4);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        assert_eq!(party_bar(&w).selectable, 3, "a dead member is not selectable");
        // The selection holds the hero and the member left off the bar: only the hero is a slot.
        let off_bar = members[3];
        assert!(!party_bar(&w).members.contains(&off_bar));
        w.party_state.selection = vec![hero, off_bar];
        assert_eq!(party_bar(&w).selected, 1);
    }

    /// 0x00635CC2-0x00635D85: slot k takes the k-th member walked, in the active party's order, the leader first; a leader
    /// set to a follower (`SetPartyLeader` 0x00636180, which rebuilds the bar at 0x0063623B) moves it to slot 0.
    #[test]
    fn rebuild_bar_0x00635b60_fills_the_slots_in_the_partys_order() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        assert_eq!(
            party_bar(&w).members,
            crate::game::party::membership::members_in_order(&w)
        );
        assert_eq!(party_bar(&w).members, vec![hero, members[0], members[1]]);
        crate::game::party::membership::set_leader(&mut w, members[1]);
        assert_eq!(party_bar(&w).members, vec![members[1], hero, members[0]]);
    }

    /// 0x00635CB7: the walk stops once four slots are filled, so of six members only the first four have a slot.
    #[test]
    fn rebuild_bar_0x00635b60_holds_at_most_four_members() {
        let (w, members) = party_of(5, Vec3::new(0.0, -3.0, 0.0));
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![w.hero(), members[0], members[1], members[2]]);
        assert!(!bar.members.contains(&members[3]) && !bar.members.contains(&members[4]));
        assert_eq!(bar.selectable, 4, "only the walked four are counted");
    }

    /// 0x00635CF9: a party id with no creature takes no slot, so the member after it takes the slot instead and the
    /// counts leave it out.
    #[test]
    fn rebuild_bar_0x00635b60_gives_a_member_with_no_creature_no_slot() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        assert!(w.destroy(members[0]).is_some());
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, members[1], members[2], members[3]]);
        assert_eq!(bar.selectable, 4);
    }

    /// 0x00635D1D: a dead member is not selectable but keeps its slot (the summoned skip at 0x00635D39, not the dead test,
    /// takes a slot away).
    #[test]
    fn rebuild_bar_0x00635b60_keeps_a_dead_members_slot_but_does_not_count_it() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
        crate::test_support::set_health(&mut w, members[1], 0.0);
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![w.hero(), members[0], members[1]]);
        assert_eq!(bar.selectable, 2);
    }

    /// 0x00635E17, 0x00635EDF: SelectedCount is the bar's slots whose member is in the selection, each slot once, whatever
    /// the selection's order or size.
    #[test]
    fn rebuild_bar_0x00635b60_counts_each_selected_slot_once() {
        let (mut w, members) = party_of(3, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        // The test world starts with its hero selected (`World::default`, `restore_selected`).
        w.party_state.selection.clear();
        assert_eq!(party_bar(&w).selected, 0, "nothing selected");
        w.party_state.selection = vec![members[2], hero, members[0]];
        assert_eq!(party_bar(&w).selected, 3);
        w.party_state.selection = vec![members[1]];
        assert_eq!(party_bar(&w).selected, 1);
    }

    /// 0x00635CAD: with no member in the party the walk is skipped: no slot is filled and both counts are 0.
    #[test]
    fn rebuild_bar_0x00635b60_of_an_empty_party_is_empty() {
        let (mut w, _) = party_of(0, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        restore_follower_state(&mut w, hero, crate::game::party::membership::UNAVAILABLE);
        w.party_state.selection = vec![hero];
        assert!(crate::game::party::membership::members_in_order(&w).is_empty());
        assert_eq!(party_bar(&w), crate::game::party::party_bar::PartyBar::default());
    }

    /// 0x00635D09 (`IsPickable` 0x006BA810): a member of the party is pickable through stealth and a cleared interactive
    /// byte (its in-party byte, 0x006BA82F), so it is still counted selectable.
    #[test]
    fn rebuild_bar_0x00635b60_counts_a_stealthed_member_selectable() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
        let state = &mut w.get_mut(members[0]).unwrap().state;
        state.insert("stealth", 1);
        state.insert("interactive", 0);
        assert!(crate::world::creature::pickable::is_pickable(&w, members[0]));
        assert_eq!(party_bar(&w).selectable, 2);
    }

    /// 0x00635D28-0x00635D39: a summoned creature in the active party (`IsSummonedCreature`, +0x604) is counted selectable,
    /// the count being taken before the test, but takes no slot and adds nothing to SelectedCount; the slot goes to the
    /// member after it, so a sixth walked member still gets the fourth slot.
    #[test]
    fn rebuild_bar_0x00635b60_gives_a_summoned_creature_no_slot_but_counts_it_selectable() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let summoned = members[0];
        w.get_mut(summoned)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        w.party_state.selection = vec![summoned];
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, members[1], members[2], members[3]]);
        assert_eq!(bar.summons.len(), 4);
        assert_eq!(bar.selectable, 5, "the summoned creature and the four with a slot");
        assert_eq!(bar.selected, 0, "the selected summoned creature is no slot's member");
        // A cleared byte (`RefreshPoolMemberState` stores 0 at 0x006BBEB3) gives it its slot back.
        w.get_mut(summoned)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 0);
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, summoned, members[1], members[2]]);
        assert_eq!((bar.selectable, bar.selected), (4, 1));
    }

    /// 0x00635DAC, 0x00635F2E: each slot carries its member's `SummonedCreatureID` (+0x614), -1 where it has none, whether
    /// the attribute was never set or stores -1.
    #[test]
    fn rebuild_bar_0x00635b60_lists_each_slots_summon() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let pet = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let key = crate::game::creature_update::SUMMONED_CREATURE_ID;
        w.get_mut(members[0]).unwrap().state.insert(key, pet as i32);
        w.get_mut(members[1]).unwrap().state.insert(key, -1);
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, members[0], members[1]]);
        assert_eq!(
            bar.summons,
            vec![
                crate::scripting::value::OBJECT_INVALID,
                pet,
                crate::scripting::value::OBJECT_INVALID
            ]
        );
        // +0x100 as stored (0x00635C27, 0x00635F2E): four entries, the slot past the three members -1 too.
        assert_eq!(
            bar.summon_slots(),
            [
                crate::scripting::value::OBJECT_INVALID,
                pet,
                crate::scripting::value::OBJECT_INVALID,
                crate::scripting::value::OBJECT_INVALID
            ]
        );
    }

    /// 0x00635E62, 0x00635EDF-0x00635EE6: SelectedCount adds a slot's selected summon to its selected member, so a slot
    /// with both selected counts twice; a summon no slot carries is not counted.
    #[test]
    fn rebuild_bar_0x00635b60_counts_a_selected_summon() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let pet = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.party_state.selection = vec![pet];
        assert_eq!(party_bar(&w).selected, 0, "no slot carries it yet");
        w.get_mut(members[0])
            .unwrap()
            .state
            .insert(crate::game::creature_update::SUMMONED_CREATURE_ID, pet as i32);
        assert_eq!(party_bar(&w).selected, 1);
        w.party_state.selection = vec![members[0], pet];
        assert_eq!(party_bar(&w).selected, 2);
        w.party_state.selection = vec![hero];
        assert_eq!(party_bar(&w).selected, 1);
    }
}
