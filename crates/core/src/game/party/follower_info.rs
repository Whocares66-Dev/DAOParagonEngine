//! A pool member's follower record: what the party keeps beside each creature of its pool (`FollowerInfo`, the value of
//! `CCParty`'s follower map +0x2A8). It holds the follower's state, which says whether the creature is in the active
//! party, on the bench, or kept away by the story; a sub-state for the scripts' own use; whether the player may change
//! the state through the picker (locked); and whether the creature follows the leader while exploring.
//!
//! The record is made when a creature joins the pool and erased when it leaves it (membership.rs); in between, scripts
//! read and write its fields (the six accessors here, each its script command's backend), the follow reads whether the
//! member follows, and a creature's save carries the four fields (`CCCreature::SaveToStruct` 0x006B2470). A creature
//! outside the pool has no record: a write to it does nothing and a read answers the record-less default.

use crate::world::World;

/// A pool member's follower state, script.ldf's `FOLLOWER_STATE_*`: ACTIVE and LOCKEDACTIVE put the creature in the
/// active party; AVAILABLE, UNAVAILABLE and SUSPENDED keep it in the pool only. A record never holds INVALID (0):
/// leaving the pool erases the record (`RemoveFromPartyPool` 0x0063B8B0), and `GetFollowerState` answers 0 for a
/// creature without one (0x00632810). Scripts and saves see the numbers [`FollowerState::script`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowerState {
    /// 1: in the active party.
    Active,
    /// 2: in the pool, free for the player to pick.
    Available,
    /// 3: in the pool, kept out of the active party by the story.
    Unavailable,
    /// 5: in the pool, set aside for a time.
    Suspended,
    /// 7: in the active party, and the picker may not drop it.
    LockedActive,
}

impl FollowerState {
    /// The number a script and a save see.
    pub fn script(self) -> i32 {
        match self {
            FollowerState::Active => 1,
            FollowerState::Available => 2,
            FollowerState::Unavailable => 3,
            FollowerState::Suspended => 5,
            FollowerState::LockedActive => 7,
        }
    }

    /// Whether the state is one of the active party's (1 or 7).
    pub fn is_active(self) -> bool {
        matches!(self, FollowerState::Active | FollowerState::LockedActive)
    }
}

/// What `SetFollowerState` (0x0063B9A0) does with the number it is given, its switch: 0 takes the creature out of the
/// active party and then the pool; 1 and 7 put it in the pool and the active party; 2, 3 and 5 take it out of the
/// active party and keep it in the pool. Any other number (4, LOADING 6, above 7) is none of these and changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowerChange {
    Leave,
    Join(FollowerState),
    Bench(FollowerState),
}

impl FollowerChange {
    /// The change a script's number asks for, none for a number the switch passes over.
    pub fn of_script(state: i32) -> Option<FollowerChange> {
        match state {
            0 => Some(FollowerChange::Leave),
            1 => Some(FollowerChange::Join(FollowerState::Active)),
            7 => Some(FollowerChange::Join(FollowerState::LockedActive)),
            2 => Some(FollowerChange::Bench(FollowerState::Available)),
            3 => Some(FollowerChange::Bench(FollowerState::Unavailable)),
            5 => Some(FollowerChange::Bench(FollowerState::Suspended)),
            _ => None,
        }
    }
}

/// The follower record (the map's value, 0xC bytes: +0 state, +4 sub-state, +8 locked, +9 follow-the-leader).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FollowerInfo {
    pub state: FollowerState,
    /// Any int a script gives (`SetFollowerSubState`); the engine reads none of it.
    pub sub_state: i32,
    /// The picker may not change this member's state (`SetFollowerLocked`); scripts still may.
    pub locked: bool,
    /// The follow plans a place for this member behind the leader (`SetFollowPartyLeader`).
    pub follows_leader: bool,
}

impl FollowerInfo {
    /// The record `AddToPool` (0x0063A020) makes for a newcomer: its state, sub-state 0, unlocked, following
    /// (`{state, 0, 0, 1}` at 0x0063A0D5 and 0x0063A0D9).
    pub fn new(state: FollowerState) -> FollowerInfo {
        FollowerInfo {
            state,
            sub_state: 0,
            locked: false,
            follows_leader: true,
        }
    }
}

/// A creature's follower record, none outside the pool.
pub fn record(world: &World, o: u32) -> Option<&FollowerInfo> {
    world.party_state().membership.record(o)
}

/// `ScriptBackend::ForScript_SetFollowerSubState` (0x00632880): the record's sub-state made the value given, any int
/// (0x006328D5); with no record nothing is written and none is made (0x006328C3). Called by the script command
/// (0x0065EAB5) and by a creature's load (`CCCreature::LoadFromStruct` 0x006BE980, 0x006BEC1B, after its follower state
/// is restored, so a creature the save left outside the pool keeps none).
pub fn for_script_set_follower_sub_state(world: &mut World, o: u32, sub_state: i32) {
    if let Some(r) = world.party_state_mut().membership.record_mut(o) {
        r.sub_state = sub_state;
    }
}

/// `ScriptBackend::ForScript_GetFollowerSubState` (0x006328E0): the record's sub-state, 0 with no record.
pub fn for_script_get_follower_sub_state(world: &World, o: u32) -> i32 {
    record(world, o).map_or(0, |r| r.sub_state)
}

/// `ScriptBackend::ForScript_SetFollowerLocked` (0x00632950): the record's locked byte made the flag given
/// (0x006329A5); with no record nothing is written and none is made (0x00632993). The script command passes its int's
/// `SETNZ` (0x0065EBA4), a creature's load its saved byte's (`CCCreature::LoadFromStruct` 0x006BE980, 0x006BEC47).
pub fn for_script_set_follower_locked(world: &mut World, o: u32, locked: bool) {
    if let Some(r) = world.party_state_mut().membership.record_mut(o) {
        r.locked = locked;
    }
}

/// `ScriptBackend::ForScript_IsFollowerLocked` (0x006329B0): the record's locked byte, false with no record.
pub fn for_script_is_follower_locked(world: &World, o: u32) -> bool {
    record(world, o).is_some_and(|r| r.locked)
}

/// `ScriptBackend::ForScript_SetFollowPartyLeader` (0x00632A20): the record's follow-the-leader byte made the flag
/// given (0x00632A75); with no record nothing is written and none is made (0x00632A63). The script command passes its
/// int's non-zero, a creature's load its saved byte's (`SETNZ` at 0x006BEC7B).
pub fn for_script_set_follow_party_leader(world: &mut World, o: u32, follow: bool) {
    if let Some(r) = world.party_state_mut().membership.record_mut(o) {
        r.follows_leader = follow;
    }
}

/// `ScriptBackend::ForScript_GetFollowPartyLeader` (0x00632A80): the record's follow-the-leader byte (0x00632AD4); with
/// no record, true (`MOV BL,1` at 0x00632A92). Read by the script command (0x0065EBC0) and by the follow's update
/// (`PartyFollow::Update` 0x00760DC0).
pub fn for_script_get_follow_party_leader(world: &World, o: u32) -> bool {
    record(world, o).is_none_or(|r| r.follows_leader)
}
