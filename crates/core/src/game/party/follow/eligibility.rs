//! Follower eligibility, perception and catch-up speed.

use super::slot_length;
use crate::game::combat::attack::reach;
use crate::game::combat::is_creature;
use crate::game::combat::perception::distance_2d;
use crate::game::commands::{CommandData, DEATHBLOW, FLAG_PLAYER, MOVE_TO_LOCATION, PLAY_ANIMATION};
use crate::world::World;
use crate::world::game::Data;

/// A follower this far from the leader catches up (0x00AE1998, the double 0x00AE7108), the offset a metre farther
/// adding 1 / 2.5 m/s (0x00760500..).
const CATCH_UP_FROM: f32 = 2.0;
const CATCH_UP_PER: f32 = 2.5;
/// What the start distance adds to a slot's length (0x00C0D230), and adds again for a standing
/// leader (0x00AE7108).
const MARGIN: f32 = 2.0;

impl crate::game::commands::queue::Orders {
    /// What a follower is doing as `PartyFollow::ShouldMove` (0x00760980) reads it: its command under way
    /// (`GetCurrentCommandType` 0x0073C600) or, with none, its queue's first (the list at +0x2CC, read by the caller
    /// itself where the type came back 0); none for idle.
    fn doing(&self) -> Option<&CommandData> {
        self.current.as_ref().or(self.commands.front())
    }
}

/// `PartyFollow::LeaderPerceives` (0x00760940): whether `leader` perceives `follower`, the follower's id in the
/// leader's perception set (+0xC18); with either missing (a null pointer, 0x00760945-0x0076094F; the two are creatures,
/// so an object that is no creature is one missing) it is taken as perceived.
pub(crate) fn leader_perceives(world: &World, leader: u32, follower: u32) -> bool {
    match (world.creature(leader), world.creature(follower)) {
        (Some(l), Some(_)) => l.perception.perceives(follower),
        _ => true,
    }
}

/// Whether a follower is to be moved (0x00760980): past its start distance, and idle, playing an
/// animation or on a move not the player's, out of a fight; or else out of the leader's
/// perception with neither in combat (then jumped).
///
/// The start distance is measured on the ground from the leader's path's end while it walks a path of more than one
/// point, undriven, its state neither idle nor turning (0x00760A06-0x00760A2F: the host's `Motion`), else from where it
/// stands; it is the follower's personal space, the slot's length and 2 m, and 2 m more while the leader's state is
/// idle or turning (0x00760A8A-0x00760AA7, the host leaving such a leader out of `motion`). Exactly at the distance
/// moves (0x00760ABD `TEST AH, 0x41`).
pub(crate) fn should_move(world: &World, tables: &dyn Data, follower: u32, leader: u32, slot: usize) -> bool {
    if world.get(follower).is_none() || world.get(leader).is_none() {
        return false;
    }
    let (Some(o_place), Some(l_place)) = (world.place(follower), world.place(leader)) else {
        return false;
    };
    // `PartyFollow::ShouldMove` (0x00760980) is given the two creatures.
    let (Some(oc), Some(lc)) = (world.creature(follower), world.creature(leader)) else {
        return false;
    };
    let motion = world.party_state().motion.get(&leader);
    let reference = motion.map_or(l_place.position, |m| m.destination);
    let standing = motion.is_none();
    let start =
        reach::per_space(world, tables, follower) + slot_length(slot) + MARGIN + if standing { MARGIN } else { 0.0 };
    // Measured in line as `Distance2D` (0x0067A000) measures it (0x00760A33-0x00760A68: the sum, then its root, each
    // stored as a float).
    if distance_2d(o_place.position, reference) < start {
        return false;
    }
    // The leader's command under way (`GetCurrentCommandType` 0x0073C600 at 0x00760AFC, which reads the current record
    // alone): a Deathblow queued, with none begun or behind another command, does not hold the party.
    if crate::game::commands::current_command_type(world, leader) == DEATHBLOW {
        return false;
    }
    // Another area, dead, or fighting: its combat data's state (`[+0xC60]`) set, or its attack target (`[+0xC60]+4`)
    // not -1 (0x00760B93-0x00760BA6), as a click's attack leaves it
    // ([`crate::game::combat::CreatureData::attack_target`]) until combat is left or the target is gone, whether its
    // Attack command is still there or not. The test before them, an active party member's follower state being ACTIVE
    // or LOCKEDACTIVE (0x00760B32-0x00760B70), holds of every creature the update asks of, so it is not made here: the
    // active members are those of state ACTIVE or LOCKEDACTIVE (`members`), the hero too, which joins the pool's
    // follower map by its state like any other (`CCParty::AddToPool` 0x0063A020, its SetHero branch), and the followers
    // outside the party are not IsInParty's.
    if o_place.area == l_place.area
        && !world.creature_dead(follower)
        && oc.combat.state().is_out()
        && oc.combat.attack_target().is_none()
    {
        match world
            .orders(follower)
            .and_then(crate::game::commands::queue::Orders::doing)
        {
            None => return true,
            // A move's player flag (6) is read from the current command while it has sub-actions left, else from the
            // queue's first (0x00760BC1-0x00760BF8): a finished player's move with nothing queued holds the follower
            // no longer.
            Some(c) if c.kind == MOVE_TO_LOCATION => {
                let read = world
                    .under_way(follower)
                    .or(world.orders(follower).and_then(|q| q.commands.front()));
                if read.is_none_or(|c| !c.flag(FLAG_PLAYER)) {
                    return true;
                }
            }
            Some(c) if c.kind == PLAY_ANIMATION => return true,
            _ => {}
        }
    }
    !lc.combat.state().is_in_combat()
        && !oc.combat.state().is_in_combat()
        && !world.creature_dead(follower)
        && !leader_perceives(world, leader, follower)
}

/// `PartyFollow::ResetCatchUp` (0x00760C60): the catch-up of every creature in the active party (+0x234) and in the
/// non-party followers' list (+0x260) is made 0 (0x00760D5F-0x00760D61); an id that is no creature (`GetCreatureById`
/// 0x005D58C0 null, 0x00760D5D) is passed over, and a creature in neither list keeps its catch-up.
pub fn reset_catch_up(world: &mut World) {
    if world.party_state().catch_up.is_empty() {
        return;
    }
    let mut catch_up = std::mem::take(&mut world.party_state_mut().catch_up);
    let membership = &world.party_state().membership;
    for &id in membership.active().iter().chain(membership.non_party()) {
        if catch_up.contains_key(&id) && is_creature(world, id) {
            catch_up.remove(&id);
        }
    }
    world.party_state_mut().catch_up = catch_up;
}

/// `PartyFollow::SetCatchUp` (0x00760460): a follower out of combat (its combat state 0) more than 2 m from the leader,
/// in 3-D, and not on the screen (`IsObjectOnScreen` 0x007C4D20) runs (distance - 2) / 2.5 m/s faster than its run
/// speed until the next plan (0x00AE1998, 0x00AE7108, 0x0076050B).
pub(crate) fn set_catch_up(world: &mut World, leader: u32, follower: u32) {
    let (Some(l), Some(_), Some(o_place)) = (world.place(leader), world.get(follower), world.place(follower)) else {
        return;
    };
    // The follower is a creature (`PartyFollow::SetCatchUp` 0x00760460 reads its combat data, +0xC60).
    if !world.creature(follower).is_some_and(|c| c.combat.state().is_out()) {
        return;
    }
    // The difference in single precision (`SUBPS`, 0x00760491), its squares summed on the x87 stack unrounded, x² + y²
    // then + z² (0x007604A5-0x007604B3), the sum stored as a float (0x007604B5) before its root (`_CIsqrt` 0x008E6240),
    // itself stored as a float (0x007604C2), as `distance_2d` takes its two.
    let [dx, dy, dz] = (l.position - o_place.position).to_array().map(f64::from);
    let sum = (dx * dx + dy * dy + dz * dz) as f32;
    let d = f64::from(sum).sqrt() as f32;
    if d > CATCH_UP_FROM && !world.party_state().on_screen.contains(&follower) {
        world
            .party_state_mut()
            .catch_up
            .insert(follower, (d - CATCH_UP_FROM) / CATCH_UP_PER);
    }
}
