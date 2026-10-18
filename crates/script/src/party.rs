//! Script functions of the party (dev/plan.md, workstream 3): who is in it and who leads it, the
//! followers' states and approval, those who follow outside it, a creature's money and its
//! heartbeat. The party is the hero and the followers whose state is active; a follower's state,
//! sub-state and approval are kept on it (its `state`), who the player controls in the world.

use crate::commands::Location;
use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::{ObjectType, World};

/// script.ldf's `FOLLOWER_STATE_ACTIVE`, `_AVAILABLE` and `_LOCKEDACTIVE`.
const ACTIVE: i32 = 1;
const AVAILABLE: i32 = 2;
/// `FOLLOWER_STATE_UNAVAILABLE` and `_SUSPENDED`: out of the party, still in its pool.
const UNAVAILABLE: i32 = 3;
const SUSPENDED: i32 = 5;
const LOCKED_ACTIVE: i32 = 7;

/// Approval's range in the game's interface, -100 to 100.
const APPROVAL: i32 = 100;

/// Who the player controls, and the creatures following outside the party.
#[derive(Clone, Debug)]
pub struct PartyData {
    /// The main controlled creature and the party's leader (one in the game: the leader is the
    /// creature the player controls); none for the hero.
    pub controlled: u32,
    /// `AddNonPartyFollower`'s, in order.
    pub non_party: Vec<u32>,
}

impl Default for PartyData {
    fn default() -> Self {
        Self {
            controlled: OBJECT_INVALID,
            non_party: Vec::new(),
        }
    }
}

fn follower_state(world: &World, o: u32) -> i32 {
    world
        .get(o)
        .and_then(|o| o.state.get("follower_state"))
        .copied()
        .unwrap_or(0)
}

/// Whether a creature is in the player's party: the hero, or a follower active in it.
pub(crate) fn in_party(world: &World, o: u32) -> bool {
    o == world.hero() || matches!(follower_state(world, o), ACTIVE | LOCKED_ACTIVE)
}

/// The party, the hero first, then its followers by id.
pub fn members(world: &World) -> Vec<u32> {
    with_states(world, &[ACTIVE, LOCKED_ACTIVE])
}

/// The party pool, the hero first: every follower with a state, UNAVAILABLE (3) and SUSPENDED (5)
/// ones too. Read in the exe: the follower-state setter (0x0063B9A0) adds a creature to the pool
/// (FUN_0063a020, the backend's list at +0x244 that GetPartyPoolList answers) for any state but
/// INVALID and takes it out only for INVALID (FUN_0063b8b0). bhm100tr_jowan_caught finds Jowan and
/// Lily, set UNAVAILABLE in the basement, by Party_GetFollowerByTag's walk of this list.
pub fn pool(world: &World) -> Vec<u32> {
    with_states(world, &[ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE])
}

fn with_states(world: &World, states: &[i32]) -> Vec<u32> {
    let hero = world.hero();
    let mut found: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&o| o != hero && states.contains(&follower_state(world, o)))
        .collect();
    found.sort_unstable();
    found.insert(0, hero);
    found
}

/// The creature the player controls, who leads the party: the hero unless another was made so
/// and is still in the party.
pub fn controlled(world: &World) -> u32 {
    let c = world.party_state.controlled;
    if c != OBJECT_INVALID && world.get(c).is_some() && in_party(world, c) {
        c
    } else {
        world.hero()
    }
}

impl Functions<'_> {
    fn state(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }

    fn set_state(&mut self, o: u32, key: &'static str, v: i32) {
        if let Some(o) = self.world.get_mut(o) {
            o.state.insert(key, v);
        }
    }

    /// A party function by its number (one `arity` lists).
    pub(crate) fn party_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Money, kept per creature, never below 0; the notice (bNotify) is the interface's.
            408 => {
                let o = m.pop_object()?;
                m.push(Value::Int(self.state(o, "money", 0)));
            }
            406 | 409 => {
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                m.pop_int()?;
                let base = if command == 406 { self.state(o, "money", 0) } else { 0 };
                self.set_state(o, "money", base.saturating_add(coppers).max(0));
            }

            // Control and leadership.
            168 => m.push(Value::Object(controlled(self.world))),
            815 | 625 => {
                // SetPrimaryControlled, SetPartyLeader: one in the game; only a party member. The
                // first makes it controllable again (its doc comment).
                let o = m.pop_object()?;
                if self.world.get(o).is_some() && in_party(self.world, o) {
                    self.world.party_state.controlled = o;
                    if command == 815 {
                        self.set_state(o, "controllable", 1);
                    }
                }
            }
            814 => {
                // SetControllable: an uncontrollable creature that was the primary controlled one
                // gives control to the next controllable member of the party after it (its doc
                // comment), the hero where there is none.
                let o = m.pop_object()?;
                let controllable = m.pop_int()? != 0;
                self.set_state(o, "controllable", controllable.into());
                if !controllable && o == controlled(self.world) {
                    let members = members(self.world);
                    let at = members.iter().position(|&p| p == o).unwrap_or(0);
                    let next = (1..members.len())
                        .map(|i| members[(at + i) % members.len()])
                        .find(|&p| self.state(p, "controllable", 1) != 0)
                        .unwrap_or(OBJECT_INVALID);
                    self.world.party_state.controlled = next;
                }
            }
            341 => {
                // GetAutoLevelFollowers: the game's option, not kept yet; off.
                m.push(Value::Int(0));
            }

            // Followers.
            706 => {
                // The party is made of the followers' states (members, pool); one leaving the
                // party gives control back to the hero (controlled()). The exe's setter
                // (0x0063B9A0) does nothing for 4 and LOADING (6).
                let o = m.pop_object()?;
                let state = m.pop_int()?;
                if !matches!(state, 4 | 6) {
                    self.set_state(o, "follower_state", state);
                }
            }
            400 | 146 => {
                // GetFollowerSubState, IsFollowerLocked: as set, else none and unlocked.
                let o = m.pop_object()?;
                let key = if command == 400 {
                    "follower_substate"
                } else {
                    "follower_locked"
                };
                m.push(Value::Int(self.state(o, key, 0)));
            }
            144 | 147 => {
                // SetFollowerSubState, SetFollowerLocked. A locked follower's state is not to be
                // changed by the player through the interface (its doc comment), which has no
                // party picker yet; scripts may still change it.
                let o = m.pop_object()?;
                let v = m.pop_int()?;
                if command == 144 {
                    self.set_state(o, "follower_substate", v);
                } else {
                    self.set_state(o, "follower_locked", (v != 0).into());
                }
            }
            768 => {
                // GetFollowPartyLeader: as SetFollowPartyLeader set it; else a party member other
                // than the leader follows (area_core sets it TRUE on followers joining).
                let o = m.pop_object()?;
                let default = in_party(self.world, o) && o != controlled(self.world);
                m.push(Value::Int(self.state(o, "follow_party_leader", default.into())));
            }
            769 => {
                // SetFollowPartyLeader: kept; following itself is the host's to play.
                let o = m.pop_object()?;
                let follow = m.pop_int()? != 0;
                self.set_state(o, "follow_party_leader", follow.into());
            }
            622 => {
                let o = m.pop_object()?;
                m.push(Value::Int(self.state(o, "approval", 0)));
            }
            324 => {
                // Only where approval is enabled (SetFollowerApprovalEnabled), within -100..100.
                let o = m.pop_object()?;
                let amount = m.pop_int()?;
                m.pop_int()?; // bNotify: the interface's
                if self.state(o, "approval_enabled", 0) != 0 {
                    let v = self.state(o, "approval", 0).saturating_add(amount);
                    self.set_state(o, "approval", v.clamp(-APPROVAL, APPROVAL));
                }
            }
            382 => {
                // Disabling it loses the approval (its doc comment).
                let o = m.pop_object()?;
                let enabled = m.pop_int()? != 0;
                self.set_state(o, "approval_enabled", enabled.into());
                if !enabled {
                    self.set_state(o, "approval", 0);
                }
            }
            829 => {
                // Does nothing while approval is disabled (its doc comment).
                let o = m.pop_object()?;
                let strref = m.pop_int()?;
                if self.state(o, "approval_enabled", 0) != 0 {
                    self.set_state(o, "approval_description", strref);
                }
            }
            351 => {
                let o = m.pop_object()?;
                let creature = self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                let list = &mut self.world.party_state.non_party;
                let added = creature && !list.contains(&o);
                if added {
                    list.push(o);
                }
                m.push(Value::Int(added.into()));
            }
            352 => {
                let o = m.pop_object()?;
                self.world.party_state.non_party.retain(|&f| f != o);
            }
            396 => {
                // AddToParty (oCreatureToAdd, oPlayer), registered by the exe and commented out of
                // script.ldf; its second object is popped and never used. The exe makes the
                // creature a party member, as SetFollowerState with FOLLOWER_STATE_ACTIVE does
                // (ScriptBackend::ForScript_ADDTOPARTY, lib-agent-2's reading).
                let o = m.pop_object()?;
                m.pop_object()?;
                if self.world.get(o).is_some() && o != self.world.hero() {
                    self.set_state(o, "follower_state", ACTIVE);
                }
            }
            397 => {
                // RemoveFromParty (oCreature): SetFollowerState(oCreature, INVALID) (0x0065E5C0 to
                // 0x0063B9A0, lib-agent-2's reading): out of the party and the pool, its follower
                // state erased, so it reads INVALID. Not the hero, nor the party's only member.
                let o = m.pop_object()?;
                let only = members(self.world).len() <= 1;
                if o != self.world.hero()
                    && !only
                    && let Some(c) = self.world.get_mut(o)
                {
                    c.state.remove("follower_state");
                }
            }
            728 => {
                // Its place in the formation behind the leader: the formation is not read, so
                // the leader's own place.
                m.pop_object()?;
                let leader = controlled(self.world);
                let l = self.world.get(leader).map_or(
                    Location {
                        area: OBJECT_INVALID,
                        ..Location::default()
                    },
                    |o| Location {
                        area: o.area,
                        position: o.position,
                        facing: o.facing,
                    },
                );
                let v = self.keep_location(l);
                m.push(v);
            }
            787 => {
                // The player's per-creature AI switch is not kept: enabled, the game's default.
                m.pop_object()?;
                m.push(Value::Int(1));
            }

            // The heartbeat: kept on the creature; the host raises its events.
            342 => {
                let o = m.pop_object()?;
                let interval = m.pop_float()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.creature.heartbeat = Some(interval);
                }
            }
            343 => {
                let o = m.pop_object()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.creature.heartbeat = None;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the party functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        168 | 341 => 0, // GetMainControlled, GetAutoLevelFollowers
        146 | 768 => 1, // IsFollowerLocked, GetFollowPartyLeader
        // SetFollowerSubState, SetFollowerLocked, SetFollowPartyLeader, SetControllable
        144 | 147 | 769 | 814 => 2,
        // GetCreatureMoney, SetPrimaryControlled, SetPartyLeader, GetFollowerSubState,
        // GetFollowerApproval, AddNonPartyFollower, RemoveNonPartyFollower,
        // GetFollowerWouldBeLocation, IsPartyAIEnabled, EndHeartbeat
        408 | 815 | 625 | 400 | 622 | 351 | 352 | 728 | 787 | 343 => 1,
        397 => 1, // RemoveFromParty, not in script.ldf (the exe's registration)
        396 => 2, // AddToParty, not in script.ldf (the exe's registration)
        // SetFollowerState, SetFollowerApprovalEnabled, SetFollowerApprovalDescription,
        // InitHeartbeat
        706 | 382 | 829 | 342 => 2,
        406 | 409 | 324 => 3, // AddCreatureMoney, SetCreatureMoney, AdjustFollowerApproval
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::tests::call;
    use Value::{Int as I, Object as O};

    #[test]
    fn money() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, 406, &[I(150), O(hero), I(1)]);
        call(&mut w, hero, 406, &[I(-50), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, 408, &[O(hero)]), [I(100)]);
        call(&mut w, hero, 406, &[I(-500), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, 408, &[O(hero)]), [I(0)]);
        call(&mut w, hero, 409, &[I(7), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, 408, &[O(hero)]), [I(7)]);
    }

    #[test]
    fn followers_join_lead_and_approve() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "follower", "", w.module(), [0.0; 3]);
        let party = |w: &mut World| call(w, hero, 504, &[O(hero)]);
        assert_eq!(party(&mut w), [Value::Array(0x43, vec![O(hero)])]);
        assert_eq!(call(&mut w, hero, 129, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, 129, &[O(f)]), [I(0)]);
        // Not a member: cannot lead.
        call(&mut w, hero, 625, &[O(f)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(hero)]);
        // The hero is ACTIVE from the start (RewardXP's "is party member"); a follower INVALID
        // until set.
        assert_eq!(call(&mut w, hero, 399, &[O(hero)]), [I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, 399, &[O(f)]), [I(0)]);
        call(&mut w, hero, 706, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, 399, &[O(f)]), [I(ACTIVE)]);
        assert_eq!(party(&mut w), [Value::Array(0x43, vec![O(hero), O(f)])]);
        call(&mut w, hero, 815, &[O(f)]);
        assert_eq!(call(&mut w, hero, 624, &[]), [O(f)]);
        assert_eq!(call(&mut w, hero, 714, &[O(f)]), [I(1)]);
        // Leaving the party gives control back; it stays in the pool.
        call(&mut w, hero, 706, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(hero)]);
        assert_eq!(call(&mut w, hero, 395, &[]), [Value::Array(0x43, vec![O(hero), O(f)])]);
        // Approval moves only once enabled, within -100..100, and is lost when disabled.
        call(&mut w, hero, 324, &[O(f), I(10), I(0)]);
        assert_eq!(call(&mut w, hero, 622, &[O(f)]), [I(0)]);
        call(&mut w, hero, 382, &[O(f), I(1)]);
        call(&mut w, hero, 324, &[O(f), I(150), I(0)]);
        assert_eq!(call(&mut w, hero, 622, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, 382, &[O(f), I(0)]);
        assert_eq!(call(&mut w, hero, 622, &[O(f)]), [I(0)]);
        // Following outside the party.
        assert_eq!(call(&mut w, hero, 351, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, 351, &[O(f)]), [I(0)]);
        call(&mut w, hero, 352, &[O(f)]);
        assert!(w.party_state.non_party.is_empty());
        // The heartbeat is kept until ended.
        call(&mut w, hero, 342, &[O(f), Value::Float(2.0)]);
        assert_eq!(w.get(f).unwrap().creature.heartbeat, Some(2.0));
        call(&mut w, hero, 343, &[O(f)]);
        assert_eq!(w.get(f).unwrap().creature.heartbeat, None);
    }

    #[test]
    fn sub_state_locked_following_and_control() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), [0.0; 3]);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), [0.0; 3]);
        // The sub-state and the lock round-trip.
        call(&mut w, hero, 144, &[O(a), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, 400, &[O(a)]), [I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, 146, &[O(a)]), [I(0)]);
        call(&mut w, hero, 147, &[O(a), I(1)]);
        assert_eq!(call(&mut w, hero, 146, &[O(a)]), [I(1)]);
        // A follower in the party follows the leader until told not to; one outside does not.
        assert_eq!(call(&mut w, hero, 768, &[O(a)]), [I(0)]);
        call(&mut w, hero, 706, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, 706, &[O(b), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, 768, &[O(a)]), [I(1)]);
        call(&mut w, hero, 769, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, 768, &[O(a)]), [I(0)]);
        // The primary controlled made uncontrollable gives control to the next controllable.
        call(&mut w, hero, 815, &[O(a)]);
        call(&mut w, hero, 814, &[O(b), I(0)]);
        call(&mut w, hero, 814, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(hero)]);
        // SetPrimaryControlled makes it controllable again.
        call(&mut w, hero, 815, &[O(b)]);
        call(&mut w, hero, 814, &[O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(b)]);
        assert_eq!(call(&mut w, hero, 341, &[]), [I(0)]);
    }

    #[test]
    fn added_to_the_party_and_removed() {
        let mut w = World::default();
        let hero = w.hero();
        let alistair = w.add(
            ObjectType::Creature,
            "gen00fl_alistair",
            "gen00fl_alistair",
            OBJECT_INVALID,
            [0.0; 3],
        );
        // AddToParty, its second object unused; then RemoveFromParty: out of the party and the
        // pool, its state INVALID (0); the hero is left be.
        call(&mut w, hero, 396, &[O(alistair), O(hero)]);
        assert_eq!(members(&w), [hero, alistair]);
        call(&mut w, hero, 397, &[O(alistair)]);
        call(&mut w, hero, 397, &[O(hero)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
        assert_eq!(call(&mut w, hero, 399, &[O(alistair)]), [I(0)]);
    }

    #[test]
    fn unavailable_and_suspended_followers_stay_in_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let jowan = w.add(ObjectType::Creature, "bhm100cr_jowan", "", w.module(), [0.0; 3]);
        let lily = w.add(ObjectType::Creature, "bhm200cr_lily", "", w.module(), [0.0; 3]);
        call(&mut w, hero, 706, &[O(jowan), I(ACTIVE)]);
        call(&mut w, hero, 706, &[O(lily), I(ACTIVE)]);
        // JOWAN_BETRAYED: both UNAVAILABLE, out of the party, in its pool still; one SUSPENDED
        // alike. LOADING (6) changes nothing; INVALID takes it out of the pool.
        call(&mut w, hero, 706, &[O(jowan), I(UNAVAILABLE)]);
        call(&mut w, hero, 706, &[O(lily), I(SUSPENDED)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(
            call(&mut w, hero, 395, &[]),
            [Value::Array(0x43, vec![O(hero), O(jowan), O(lily)])]
        );
        call(&mut w, hero, 706, &[O(lily), I(6)]);
        assert_eq!(call(&mut w, hero, 399, &[O(lily)]), [I(SUSPENDED)]);
        call(&mut w, hero, 706, &[O(jowan), I(0)]);
        assert_eq!(pool(&w), [hero, lily]);
    }
}
