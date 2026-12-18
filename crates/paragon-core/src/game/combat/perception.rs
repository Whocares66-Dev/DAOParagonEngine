//! A creature's senses: whom it perceives, and the two events that tell its script, PERCEPTION_APPEAR and
//! PERCEPTION_DISAPPEAR.
//!
//! What it holds: each creature's [`Perception`], the set of creatures it perceives, the creatures whose hostility
//! toward it changed and are to be announced again, and the countdown of its stealth check. No other code writes them.
//!
//! What happens, at each creature's turn in the world's update ([`perceive_one`], explore and combat modes alone, a
//! living creature in a room):
//! 1. its stealth countdown is lowered by its update's time ([`Perception::count_down`]);
//! 2. each creature a change of group or group hostility put on its pending list is announced again: APPEAR with int 2
//!    = 1 ([`events::announce_hostility_changes`]);
//! 3. each perceived creature that is gone, in another area or an unseen room, dead, inactive, 60 m or more away on the
//!    ground, or hostile and in stealth is lost: DISAPPEAR, then off its melee rings and out of the set
//!    (`scan::let_go_of_lost`); range and sight are no tests for staying;
//! 4. the newcomers, in the area's creature tree's walk order about it (`scan::find_newcomers`): a non-hostile within
//!    range
//!    is added, a hostile only in sight, a hostile in stealth never (it only re-arms the countdown and is announced
//!    when the countdown is due); the party's leader also takes the creatures the party's Survival tracks, into the
//!    party's tracked set and with no event;
//! 5. with no stealthed hostile met in 3 or 4, the countdown is zeroed, so the next sighting of one is at once.
//!
//! An add puts the id in the set before APPEAR is queued, so the event's handler finds it there. A death forgets
//! everything with no event ([`clear_perception_list`](crate::game::combat::perception::clear_perception_list)); so
//! does the scripts' ClearPerceptionList. Neither event is raised where either creature is a non-combatant (combatant
//! type 1) and the other is no active party member.
//!
//! The newcomers come out of the area's creature tree ([`crate::world::area::creature_tree`], rebuilt once a frame
//! before the creatures' updates); the party's tracking they consult is refreshed where the party changes.
//!
//! In the exe: `CCCreature::UpdatePerception` 0x006B89B0 (1 to 5), `IsStillPerceived` 0x006A8D60 (3),
//! `FindPerceptionNewcomers` 0x006B8540 (4), `AddPerceived` 0x006B3240, `SendPerceptionAppear` 0x006AFCF0,
//! `ResetStealthCheckCountdown` 0x006A3690, `ForScript_ClearPerceptionList` 0x006B8D20, `TriggerPerception` 0x006B32A0,
//! `OnGroupChanged` 0x006B8250 and `QueuePerceivedOfGroup` 0x006B8470 (the pending list); DAOLib dev/COMBAT.md,
//! "Perception".

use crate::game::combat::hostile_to;
use crate::world::World;
use std::collections::BTreeSet;

mod events;
mod hostility;
mod scan;
mod tracking;
mod visibility;

pub(crate) use events::{appear, trigger_perception};
pub use hostility::cache_hostility;
#[cfg(test)]
pub(crate) use hostility::group;
pub(crate) use hostility::{group_changed, group_hostility_changed};
pub use scan::perceive_one;
pub use tracking::{Survival, Tracking, refresh_survival};
pub use visibility::{EYE_HEIGHT, distance_2d, still_perceived_in_own_range};

/// What a perceiver's update is asked of the host: `view` whether the second creature stands in a room the first's room
/// sees (the room's visibility list and its own room; a creature in no room sees no one), `rooms` the rooms a
/// creature's room sees (its newcomers' query is made with them, its room +0x278, 0x006B8674), and `sight`, asked of a
/// hostile newcomer only, the rest: in another room the rooms connected through open doors (0x00687EC0), and always the
/// eye-to-eye segment (0x0067C530, z + 1.8, closed doors and collision placeables blocking, creatures not).
#[derive(Clone, Copy)]
pub struct Senses<'a> {
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    pub rooms: crate::world::area::creature_tree::RoomsSeen<'a>,
    pub sight: &'a dyn Fn(&World, u32, u32) -> bool,
}

/// script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`.
pub const APPEAR: i32 = crate::scripting::event_types::perception::APPEAR;
pub const DISAPPEAR: i32 = crate::scripting::event_types::perception::DISAPPEAR;

/// The perception class the stats are made with (`perceptionClass(9)`, `CCCreatureStats::CCCreatureStats` 0x0071E940,
/// the store at 0x0071E9AB): the ranges.gda (m2da 134) row `CCCreatureStats::LoadFromTemplate` (0x0071F520) reads the
/// range at where the template has no PerceptionClass (its `ReadFieldBYTE` 0x0071F5D3 answers the class it was given,
/// the row pushed at 0x0071F5F5).
pub const PERCEPTION_CLASS_CONSTRUCTED: i32 = 9;

/// Base ability id for the four Survival ranks, 100051 to 100054.
pub(crate) const SURVIVAL_ABILITY: i32 = 100_050;

/// What a creature perceives, and what its perception keeps between its updates (`CCCreature` +0xC18, +0xC28, +0xC38
/// and the stats' +0x68). The due byte of the stealth check (+0xC3C) lives only through one update
/// ([`Perception::count_down`]'s answer). Not saved: a load starts each creature perceiving no one
/// (`CCCreature::SaveToStruct` 0x006B2470 writes none of it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perception {
    /// The creatures it perceives (+0xC18, a `std::set<uint>`): ascending ids, each once, the order the scripts' lists,
    /// the AI and the lost walk see.
    perceived: BTreeSet<u32>,
    /// Perceived creatures whose hostility toward it a change of group or group hostility may have changed, announced
    /// again at its next update (+0xC28, a `std::vector` pushed with no test: an id put on twice is announced twice).
    pending: Vec<u32>,
    /// The stealth check's countdown, in milliseconds (+0xC38): armed when it meets a stealthed hostile, lowered by
    /// each of its updates; at 0 or below the check is due.
    stealth_countdown_ms: f32,
    /// How far it perceives newcomers, in metres (the stats' +0x68): 0.0 as made (0x0071E970), then what its template's
    /// load read ([`Perception::set_range`]); a creature no template loaded perceives no newcomer.
    range: f32,
}

impl Perception {
    /// Whether it perceives `id`.
    pub fn perceives(&self, id: u32) -> bool {
        self.perceived.contains(&id)
    }

    /// Whom it perceives, in ascending id.
    pub fn perceived(&self) -> impl Iterator<Item = u32> + '_ {
        self.perceived.iter().copied()
    }

    /// Whether it perceives no one.
    pub fn is_empty(&self) -> bool {
        self.perceived.is_empty()
    }

    /// Its perception range (the stats' +0x68), 0 for none.
    pub fn range(&self) -> f32 {
        self.range
    }

    /// Its perception range, ranges.gda's PrimaryRange at its template's PerceptionClass,
    /// [`PERCEPTION_CLASS_CONSTRUCTED`] where it has none (`LoadFromTemplate` 0x0071F60D, stored only where the row has
    /// the cell).
    pub fn set_range(&mut self, metres: f32) {
        self.range = metres;
    }

    /// `AddPerceived`'s insert (0x006B3240, at 0x006B324D): `id` taken into the set; false where it was there already.
    pub(crate) fn insert(&mut self, id: u32) -> bool {
        self.perceived.insert(id)
    }

    /// `id` let go (the lost walk's erase, 0x006B8C40).
    pub(crate) fn remove(&mut self, id: u32) {
        self.perceived.remove(&id);
    }

    /// `ForScript_ClearPerceptionList` (0x006B8D20): the set and the pending list emptied, no event.
    pub(crate) fn forget_all(&mut self) {
        self.perceived.clear();
        self.pending.clear();
    }

    /// `id` put on the pending list, to be announced again (`push_back`, 0x006B8326, 0x006B841A, 0x006B84CF).
    fn announce_again(&mut self, id: u32) {
        self.pending.push(id);
    }

    /// The countdown lowered by an update's milliseconds, where it runs (above 0); whether the check is now due, 0 or
    /// below (0x006B8A36, the due byte +0xC3C at 0x006B8A57).
    fn count_down(&mut self, ms: f32) -> bool {
        if self.stealth_countdown_ms > 0.0 {
            self.stealth_countdown_ms -= ms;
        }
        self.stealth_countdown_ms <= 0.0
    }

    /// Whether the countdown runs (above 0, `ResetStealthCheckCountdown` 0x006A369A).
    fn counting(&self) -> bool {
        self.stealth_countdown_ms > 0.0
    }

    /// The countdown armed to `ms`.
    fn arm(&mut self, ms: f32) {
        self.stealth_countdown_ms = ms;
    }

    /// The countdown zeroed: no stealthed hostile met this update (0x006B8CF6).
    fn disarm(&mut self) {
        self.stealth_countdown_ms = 0.0;
    }

    /// For tests of other areas: the set made `ids`, as if each had been perceived, with no event.
    #[cfg(test)]
    pub(crate) fn replace(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.perceived = ids.into_iter().collect();
    }

    /// For tests of other areas: `ids` taken into the set as well, with no event.
    #[cfg(test)]
    pub(crate) fn extend(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.perceived.extend(ids);
    }

    /// For tests of other areas: the pending list as it stands.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> &[u32] {
        &self.pending
    }
}

/// Part of `ForScript_ClearPerceptionList` (0x006B8D20) (the creature found by its id): a creature's perception
/// forgotten, with no event; by a death (`OnHealthChanged` 0x006BC516) and by the scripts' ClearPerceptionList.
pub(crate) fn clear_perception_list(world: &mut World, o: u32) {
    if let Some(x) = world.creature_mut(o) {
        x.perception.forget_all();
    }
}

/// Whether a creature perceives a hostile (`IsPerceivingHostiles` 0x006AC230): each one it perceives asked
/// `IsObjectHostile`, with no test of death or activity, so one that died counts until its perception drops it.
pub(crate) fn perceives_hostiles(world: &World, o: u32) -> bool {
    world
        .creature(o)
        .is_some_and(|c| c.perception.perceived().any(|p| hostile_to(world, o, p)))
}

#[cfg(test)]
mod tracking_tests {
    use crate::world::World;

    /// Fixture: the creature each world's party tracks.
    const MADE: u32 = 31;
    const NEXT: u32 = 42;

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), the party's tracking it kept
    /// shall be the rules' world's; when a module is unloaded for the next, the next module's shall stand in its place.
    #[test]
    fn the_tracking_comes_with_the_world_moved_in_and_the_next_module() {
        let mut made = World::default();
        made.tracking_mut().tracked.push(MADE);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.tracking().tracked, [MADE]);
        let mut next = World::default();
        next.tracking_mut().tracked.push(NEXT);
        world.unload_module(next);
        assert_eq!(world.tracking().tracked, [NEXT]);
    }
}
