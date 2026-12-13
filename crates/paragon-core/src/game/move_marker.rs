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

/// Selected, living party members with a player move target (UpdatePartyAreaSlot, 0x006AE780).
/// The host orders these by object ID before allocating presentation serials.
pub fn destinations(world: &World) -> impl Iterator<Item = (u32, Vec3)> + '_ {
    crate::game::party::selection::selected_creatures(world)
        .filter(|&id| crate::game::party::membership::in_party(world, id) && !world.creature_dead(id))
        .filter_map(|id| Some((id, get_move_to_location_target(world, id)?)))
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

        for (member, x) in [(hero, 1.0), (a, 2.0), (b, 3.0)] {
            order(&mut w, member, Vec3::new(x, 0.0, 0.0), true);
        }
        assert_eq!(
            destinations(&w).map(|(id, at)| (id, at.x)).collect::<Vec<_>>(),
            [(hero, 1.0), (a, 2.0)]
        );
        w.set_dead_for_test(a, true);
        assert_eq!(destinations(&w).count(), 1);
        w.set_dead_for_test(a, false);
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(destinations(&w).map(|(id, _)| id).collect::<Vec<_>>(), [hero]);
    }

    #[test]
    fn newest_move_takes_precedence_over_current_even_when_not_player_issued() {
        let mut w = World::default();
        let hero = w.hero();
        let at = Vec3::new(1.0, 2.0, 0.0);
        order(&mut w, hero, at, true);
        let orders = w.orders_mut(hero).unwrap();
        orders.current = orders.commands.pop_front();
        assert_eq!(destinations(&w).next(), Some((hero, at)));
        order(&mut w, hero, Vec3::ZERO, false);
        let orders = w.orders_mut(hero).unwrap();
        orders.commands.push_front(orders.current.clone().unwrap());
        orders.commands.push_back(CommandData::default());
        assert_eq!(destinations(&w).next(), None);
        w.orders_mut(hero).unwrap().commands.clear();
        assert_eq!(destinations(&w).next(), Some((hero, at)));
    }
}
