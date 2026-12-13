//! The destination marker of a move order (#353): the "Movement Indicator", vfx row 30000 (`SR_MOV`), drawn at the
//! place each selected member of the party was ordered to walk to.
//!
//! `CCCreature::UpdatePartyAreaSlot` (0x006AE780), which `CCParty::RefreshMembers` (0x00630040) runs for each active
//! member in the explore and the combat mode's update (`GameModeExplore::UpdatePartyFollowers` 0x0070C020): a creature
//! in the party that is selected (`CCParty::IsSelected` 0x006316D0, the whole selection +0x184, not the controlled
//! creature alone) and not dead (slot 0x1D0) and whose `move_target` answers has its place held in an **area slot**;
//! otherwise any slot it holds is released. So a group ordered together shows a marker at each member's own place. A
//! held slot is kept while the target stays the same; a new target releases it (`ReleaseAreaSlot` 0x006A0D40:
//! `CCArea::StopVfxByKey` 0x0067D110 hides the pooled visual and frees its entry) and reserves another
//! (`ReserveAreaSlot` 0x006A0CE0: `CCArea::PlacePooledVfx` 0x00685E50 takes a free pooled visual of the area, else
//! places a new one of row 30000, and shows it at the position). The pool is the exe's way of not making visuals again;
//! here a slot is a serial the host draws a visual by, and Bevy's entities need no pool.

use crate::game::commands::{FLAG_PLAYER, MOVE_TO_LOCATION};
use crate::math::Vec3;
use crate::world::World;
use std::collections::HashMap;

/// `vfx_base` row 30000, "Movement Indicator" (`CCArea::PlacePooledVfx`'s row).
pub const MOVEMENT_INDICATOR: i32 = 30000;

/// `CCCreature::GetMoveToLocationTarget` (0x006AD9A0): the place of the creature's last queued move to a location
/// (command type 0x14), the queue walked from its newest back, else the command under way if it is one; true only where
/// that command is the player's (flag 6, `FLAG_PLAYER`).
fn get_move_to_location_target(world: &World, creature: u32) -> Option<Vec3> {
    let o = world.orders(creature)?;
    let command = o
        .commands
        .iter()
        .rev()
        .find(|c| c.kind == MOVE_TO_LOCATION)
        .or_else(|| o.current.as_ref().filter(|c| c.kind == MOVE_TO_LOCATION))?;
    command
        .flag(FLAG_PLAYER)
        .then(|| command.location.as_ref().map(|l| l.position))
        .flatten()
}

/// The area slots the creatures hold (`CCCreature` +0xA14, with the place kept at +0xA20).
#[derive(Default, Debug)]
pub struct AreaSlots {
    held: HashMap<u32, Slot>,
    next: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    /// Which reservation: a new one each time the target changes.
    pub serial: u32,
    pub at: Vec3,
}

impl AreaSlots {
    /// `UpdatePartyAreaSlot` for one creature: its slot after the update, none where it holds none.
    pub fn update(&mut self, world: &World, creature: u32) -> Option<Slot> {
        let wanted = (crate::game::party::membership::in_party(world, creature)
            && crate::game::party::selection::selected_creatures(world).any(|id| id == creature)
            && !world.creature_dead(creature))
        .then(|| get_move_to_location_target(world, creature))
        .flatten();
        let Some(at) = wanted else {
            self.held.remove(&creature);
            return None;
        };
        if self.held.get(&creature).is_some_and(|s| s.at != at) {
            self.held.remove(&creature);
        }
        let next = &mut self.next;
        Some(*self.held.entry(creature).or_insert_with(|| {
            *next += 1;
            Slot { serial: *next, at }
        }))
    }

    /// `CCCreature::ReleaseAreaSlot` (0x006A0D40): the creature's slot let go.
    fn release_area_slot(&mut self, creature: u32) {
        self.held.remove(&creature);
    }

    /// `CCParty::RemoveMembersAreaEntries` (0x006300B0): the slot of each member of the active party let go.
    pub fn remove_members_area_entries(&mut self, world: &World) {
        let ecs = world.ecs();
        let Some(mut query) = ecs.try_query::<&crate::world::state::object_table::ObjectId>() else {
            return;
        };
        // Releasing independent reservations has no order-dependent effects.
        for id in query.iter(ecs) {
            if crate::game::party::membership::in_party(world, id.0) {
                self.release_area_slot(id.0);
            }
        }
    }

    /// The slots held now, by creature.
    pub fn held(&self) -> impl Iterator<Item = (u32, Slot)> + '_ {
        self.held.iter().map(|(&c, &s)| (c, s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::{CommandData, Location};

    fn order(w: &mut World, creature: u32, at: Vec3, player: bool) {
        let mut c = CommandData {
            kind: MOVE_TO_LOCATION,
            location: Some(Location {
                position: at,
                ..Location::default()
            }),
            flags: vec![false; FLAG_PLAYER + 1],
            ..CommandData::default()
        };
        c.flags[FLAG_PLAYER] = player;
        let o = w.orders_mut(creature).unwrap();
        o.commands.clear();
        o.commands.push_back(c);
    }

    /// While a party member is selected, alive and holds a move order of the player's, the game shall keep a
    /// destination marker at that order's place, for every selected member and not the first alone; a member not
    /// selected has none.
    /// [CCCreature::UpdatePartyAreaSlot 0x006AE780; CCParty::IsSelected 0x006316D0; RefreshMembers 0x00630040]
    #[test]
    fn every_selected_member_with_a_players_order_has_its_marker() {
        use crate::game::party::selection::set_selection_list;
        let (mut w, hero, a, b) = crate::game::party::tests_support::hero_a_b();
        assert!(set_selection_list(&mut w, &[hero, a], true));
        let mut slots = AreaSlots::default();
        for (member, x) in [(hero, 1.0), (a, 2.0), (b, 3.0)] {
            order(&mut w, member, Vec3::new(x, 0.0, 0.0), true);
        }
        let first = slots.update(&w, hero).expect("the first selected");
        let second = slots.update(&w, a).expect("a selected member that is not the first");
        assert_eq!((first.at.x, second.at.x), (1.0, 2.0), "each at its own place");
        assert_eq!(slots.update(&w, b), None, "a member not selected");
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(
            slots.update(&w, a),
            None,
            "its marker goes when it is no longer selected"
        );
    }

    /// The marker follows the player's own move order of a selected member: kept while the place stays, replaced when
    /// it changes, gone when the order is (0x006AE780); a move a script gave (not the player's) shows none.
    #[test]
    fn the_marker_follows_the_controlled_creatures_player_order() {
        let mut w = World::default();
        let hero = w.hero();
        let mut slots = AreaSlots::default();
        order(&mut w, hero, Vec3::new(1.0, 2.0, 0.0), false);
        assert_eq!(slots.update(&w, hero), None);
        order(&mut w, hero, Vec3::new(1.0, 2.0, 0.0), true);
        let first = slots.update(&w, hero).expect("a marker");
        assert_eq!(slots.update(&w, hero), Some(first), "the same place keeps its slot");
        order(&mut w, hero, Vec3::new(5.0, 2.0, 0.0), true);
        let moved = slots.update(&w, hero).unwrap();
        assert_ne!(moved.serial, first.serial);
        // Dialogue mode's enter lets a member's slot go (`RemoveMembersAreaEntries` 0x006300B0); its next update
        // reserves anew.
        slots.remove_members_area_entries(&w);
        assert_ne!(slots.update(&w, hero).unwrap().serial, moved.serial);
        w.orders_mut(hero).unwrap().commands.clear();
        assert_eq!(slots.update(&w, hero), None);
    }
}
