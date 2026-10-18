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
    /// The party's leader as `SetPartyLeader` made it (the exe's party+0x1E8, its own attribute,
    /// not the controlled creature: DAOLib dev/script_commands/Party.md, 0x00636180); none for
    /// the controlled creature. `SetPrimaryControlled` gives the lead back to the controlled one
    /// (inferred: its 0x006368F0 is not read past the selection).
    pub leader: u32,
    /// `AddNonPartyFollower`'s, in order.
    pub non_party: Vec<u32>,
}

impl Default for PartyData {
    fn default() -> Self {
        Self {
            controlled: OBJECT_INVALID,
            leader: OBJECT_INVALID,
            non_party: Vec::new(),
        }
    }
}

/// The party's leader (`GetPartyLeader`): as `SetPartyLeader` made it while it is there, else
/// the creature the player controls.
pub fn leader(world: &World) -> u32 {
    let l = world.party_state.leader;
    if l != OBJECT_INVALID && world.get(l).is_some() {
        l
    } else {
        controlled(world)
    }
}

/// Whether a creature has an entry in the party's follower map (the exe's party+0x2A8, which
/// holds the sub-state, the lock and follow-the-leader): taken to be a member of the pool, whose
/// adder (0x0063A020) makes the entries (DAOLib dev/PARTY.md; where the map's entries are made
/// and erased is not read past that).
fn has_follower_entry(world: &World, o: u32) -> bool {
    pool(world).contains(&o)
}

fn is_creature(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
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

    /// Whose money a creature's is: the hero's (the party's purse) for a member of the party pool,
    /// else its own; none for anything not a creature.
    fn purse(&self, o: u32) -> Option<u32> {
        if !is_creature(self.world, o) {
            return None;
        }
        Some(if pool(self.world).contains(&o) {
            self.world.hero()
        } else {
            o
        })
    }

    /// A party function by its number (one `arity` lists).
    pub(crate) fn party_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Money, a creature's alone, in copper: a member of the party pool's is the party's purse,
            // shared (the exe replaces its inventory with the party's when it joins the pool, its
            // money moved in: DAOLib dev/script_commands/inventory.md), kept here on the hero;
            // SetFollowerState moves a joining creature's own money in. The notice (bNotify) is
            // the interface's.
            408 => {
                // GetCreatureMoney (0x0066A980): 0 for anything not a creature.
                let o = m.pop_object()?;
                let v = self.purse(o).map_or(0, |p| self.state(p, "money", 0));
                m.push(Value::Int(v));
            }
            409 => {
                // SetCreatureMoney (0x0066AA00): the total as given, no clamp (a negative one is
                // kept); nothing for anything not a creature.
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                m.pop_int()?;
                if let Some(p) = self.purse(o) {
                    self.set_state(p, "money", coppers);
                }
            }
            406 => {
                // AddCreatureMoney: not read in the exe; added, never below 0.
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                m.pop_int()?;
                if let Some(p) = self.purse(o) {
                    let v = self.state(p, "money", 0).saturating_add(coppers).max(0);
                    self.set_state(p, "money", v);
                }
            }

            // Control and leadership.
            168 => m.push(Value::Object(controlled(self.world))),
            815 => {
                // SetPrimaryControlled (0x00661050, DAOLib dev/script_commands/spells_combat.md):
                // SetControllable(TRUE) on it, then, if it is alive, it is made the controlled
                // creature (0x006368F0), in the active party only (script.ldf). The exe crashes on
                // an invalid or non-creature object (SetControllable's null `this`, 0x00661092);
                // here nothing is done.
                let o = m.pop_object()?;
                if is_creature(self.world, o) {
                    self.set_state(o, "controllable", 1);
                    let alive = self.world.get(o).is_some_and(|c| !c.dead);
                    if alive && in_party(self.world, o) {
                        self.world.party_state.controlled = o;
                        self.world.party_state.leader = OBJECT_INVALID;
                    }
                }
            }
            625 => {
                // SetPartyLeader (0x00636180, Party.md): the leader is any creature found, in the
                // active party or not; who the player controls does not change. Not done: the
                // talk table's gender set from it, and its move to the front of the active party.
                let o = m.pop_object()?;
                if is_creature(self.world, o) {
                    self.world.party_state.leader = o;
                }
            }
            814 => {
                // SetControllable (0x006A5F40, spells_combat.md): the flag on a creature alone. Made
                // uncontrollable, it leaves the selection; if that left the party with no controlled
                // creature, the first member of the active party (in its order) controllable and
                // alive is made controlled, or none (here the hero, `controlled`'s fallback).
                let o = m.pop_object()?;
                let controllable = m.pop_int()? != 0;
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                self.set_state(o, "controllable", controllable.into());
                if !controllable && o == controlled(self.world) {
                    let next = members(self.world)
                        .into_iter()
                        .find(|&p| self.state(p, "controllable", 1) != 0 && self.world.get(p).is_some_and(|c| !c.dead))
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
                    let was_in_pool = pool(self.world).contains(&o);
                    self.set_state(o, "follower_state", state);
                    // A creature joining the pool has its money moved into the party's purse,
                    // as its inventory is replaced by the party's (0x0063A020 to 0x006A8C10:
                    // DAOLib dev/script_commands/items.md, "The party's inventory is one
                    // object"); its own items stay its own here (each creature keeps its own).
                    let hero = self.world.hero();
                    if !was_in_pool && o != hero && pool(self.world).contains(&o) {
                        let own = self.state(o, "money", 0);
                        if let Some(c) = self.world.get_mut(o) {
                            c.state.remove("money");
                        }
                        let purse = self.state(hero, "money", 0).saturating_add(own);
                        self.set_state(hero, "money", purse);
                    }
                }
            }
            400 | 146 => {
                // GetFollowerSubState, IsFollowerLocked (0x006328E0, 0x006329B0, Party.md): the
                // follower map's entry +4 and +8; 0 for a creature with no entry (not in the pool,
                // or not a creature at all).
                let o = m.pop_object()?;
                let key = if command == 400 {
                    "follower_substate"
                } else {
                    "follower_locked"
                };
                let v = if has_follower_entry(self.world, o) {
                    self.state(o, key, 0)
                } else {
                    0
                };
                m.push(Value::Int(v));
            }
            144 | 147 => {
                // SetFollowerSubState (any int, as given), SetFollowerLocked (non-zero is 1)
                // (0x00632880, 0x00632950, Party.md): written to the follower map's entry, with no
                // event; a creature with no entry is given none. A locked follower's state is not
                // to be changed by the player through the interface (its doc comment), which has
                // no party picker yet; scripts may still change it.
                let o = m.pop_object()?;
                let v = m.pop_int()?;
                if has_follower_entry(self.world, o) {
                    if command == 144 {
                        self.set_state(o, "follower_substate", v);
                    } else {
                        self.set_state(o, "follower_locked", (v != 0).into());
                    }
                }
            }
            768 => {
                // GetFollowPartyLeader (0x00632A80, Party.md): the follower map's entry +9; TRUE
                // for a creature with no entry (the backend's default). An entry never set reads
                // as a party member other than the leader following (inferred: where the entry's
                // first value comes from is not read; area_core sets it TRUE on followers joining).
                let o = m.pop_object()?;
                let v = if has_follower_entry(self.world, o) {
                    let default = in_party(self.world, o) && o != controlled(self.world);
                    self.state(o, "follow_party_leader", default.into())
                } else {
                    1
                };
                m.push(Value::Int(v));
            }
            769 => {
                // SetFollowPartyLeader (0x00632A20, Party.md): non-zero is 1, written to the
                // follower map's entry, none given to a creature without one. Following itself is
                // the host's to play.
                let o = m.pop_object()?;
                let follow = m.pop_int()? != 0;
                if has_follower_entry(self.world, o) {
                    self.set_state(o, "follow_party_leader", follow.into());
                }
            }
            622 => {
                let o = m.pop_object()?;
                m.push(Value::Int(self.state(o, "approval", 0)));
            }
            324 => {
                // Only where approval is enabled (SetFollowerApprovalEnabled made its record),
                // within -100..100 (0x006311A0, Party.md). bNotify queues the floating approval
                // notice for a pool member, record or not: the interface's, none here.
                let o = m.pop_object()?;
                let amount = m.pop_int()?;
                m.pop_int()?;
                if self.state(o, "approval_enabled", 0) != 0 {
                    let v = self.state(o, "approval", 0).saturating_add(amount);
                    self.set_state(o, "approval", v.clamp(-APPROVAL, APPROVAL));
                }
            }
            382 => {
                // Enabled with no record makes one, approval 0 and no description; disabled with
                // one deletes it, its approval and description lost (0x00635960, Party.md).
                let o = m.pop_object()?;
                let enabled = m.pop_int()? != 0;
                let had = self.state(o, "approval_enabled", 0) != 0;
                if enabled != had {
                    self.set_state(o, "approval_enabled", enabled.into());
                    self.set_state(o, "approval", 0);
                    if let Some(c) = self.world.get_mut(o) {
                        c.state.remove("approval_description");
                    }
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
                // AddNonPartyFollower (0x006342E0, Party.md): a creature in neither the list nor
                // the party pool is added and made active if it was not; TRUE. Else FALSE. What its
                // +0x240, slot +0x154 and the party's slot +0x64 do is not read.
                let o = m.pop_object()?;
                let creature = is_creature(self.world, o);
                let in_pool = pool(self.world).contains(&o);
                let list = &mut self.world.party_state.non_party;
                let added = creature && !in_pool && !list.contains(&o);
                if added {
                    list.push(o);
                    if let Some(c) = self.world.get_mut(o) {
                        c.active = true;
                    }
                }
                m.push(Value::Int(added.into()));
            }
            352 => {
                // RemoveNonPartyFollower (0x00631E00): out of the list; not made inactive.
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
                // IsPartyAIEnabled (0x0066AC60, Party.md): the creature's tactics object's switch;
                // FALSE for anything not a creature. The switch is not kept (who sets it is not
                // read): a creature's reads enabled, the game's default.
                let o = m.pop_object()?;
                m.push(Value::Int(is_creature(self.world, o).into()));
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
        // SetCreatureMoney does not clamp (inventory.md, 0x0066AA00).
        call(&mut w, hero, 409, &[I(-5), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, 408, &[O(hero)]), [I(-5)]);
        // The party pool's purse is one; a creature outside it has its own; a placeable none.
        let f = w.add(ObjectType::Creature, "f", "", w.module(), [0.0; 3]);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), [0.0; 3]);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), [0.0; 3]);
        call(&mut w, hero, 706, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, 409, &[I(40), O(f), I(0)]);
        assert_eq!(call(&mut w, hero, 408, &[O(hero)]), [I(40)]);
        call(&mut w, hero, 409, &[I(3), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, 408, &[O(stranger)]), [I(3)]);
        assert_eq!(call(&mut w, hero, 408, &[O(f)]), [I(40)]);
        call(&mut w, hero, 409, &[I(9), O(chest), I(0)]);
        assert_eq!(call(&mut w, hero, 408, &[O(chest)]), [I(0)]);
        // Joining the pool, a creature's own money goes into the party's purse.
        call(&mut w, hero, 706, &[O(stranger), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, 408, &[O(hero)]), [I(43)]);
        // Changing state within the pool moves nothing more.
        call(&mut w, hero, 706, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, 408, &[O(stranger)]), [I(43)]);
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
        // Disabling then enabling again: approval 0 and no description.
        call(&mut w, hero, 382, &[O(f), I(1)]);
        call(&mut w, hero, 829, &[O(f), I(1234)]);
        call(&mut w, hero, 324, &[O(f), I(-30), I(1)]);
        assert_eq!(call(&mut w, hero, 622, &[O(f)]), [I(-30)]);
        call(&mut w, hero, 382, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, 622, &[O(f)]), [I(-30)]);
        call(&mut w, hero, 382, &[O(f), I(0)]);
        call(&mut w, hero, 382, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, 622, &[O(f)]), [I(0)]);
        assert!(!w.get(f).unwrap().state.contains_key("approval_description"));
        // Following outside the party: not for one in the pool; out of it, added and made
        // active. Removed, it stays active.
        assert_eq!(call(&mut w, hero, 351, &[O(f)]), [I(0)]);
        call(&mut w, hero, 706, &[O(f), I(0)]);
        w.get_mut(f).unwrap().active = false;
        assert_eq!(call(&mut w, hero, 351, &[O(f)]), [I(1)]);
        assert!(w.get(f).unwrap().active);
        assert_eq!(call(&mut w, hero, 351, &[O(f)]), [I(0)]);
        call(&mut w, hero, 352, &[O(f)]);
        assert!(w.party_state.non_party.is_empty());
        assert!(w.get(f).unwrap().active);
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
        // Out of the pool, it has no follower entry: nothing is kept, the getters answer 0, and
        // GetFollowPartyLeader TRUE (Party.md).
        call(&mut w, hero, 144, &[O(a), I(4)]);
        call(&mut w, hero, 147, &[O(a), I(1)]);
        call(&mut w, hero, 769, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, 400, &[O(a)]), [I(0)]);
        assert_eq!(call(&mut w, hero, 146, &[O(a)]), [I(0)]);
        assert_eq!(call(&mut w, hero, 768, &[O(a)]), [I(1)]);
        // In the pool, the sub-state and the lock round-trip.
        call(&mut w, hero, 706, &[O(a), I(AVAILABLE)]);
        call(&mut w, hero, 144, &[O(a), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, 400, &[O(a)]), [I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, 146, &[O(a)]), [I(0)]);
        call(&mut w, hero, 147, &[O(a), I(1)]);
        assert_eq!(call(&mut w, hero, 146, &[O(a)]), [I(1)]);
        // A follower in the party follows the leader until told not to; one in the pool outside
        // it does not.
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
    fn leader_control_and_party_ai() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), [0.0; 3]);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), [0.0; 3]);
        let door = w.add(ObjectType::Placeable, "door", "", w.module(), [0.0; 3]);
        call(&mut w, hero, 706, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, 706, &[O(b), I(ACTIVE)]);
        // SetPartyLeader: any creature leads, control unchanged; a placeable does not.
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), [0.0; 3]);
        call(&mut w, hero, 625, &[O(stranger)]);
        assert_eq!(call(&mut w, hero, 624, &[]), [O(stranger)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(hero)]);
        call(&mut w, hero, 625, &[O(door)]);
        assert_eq!(call(&mut w, hero, 624, &[]), [O(stranger)]);
        // SetPrimaryControlled: control and the lead; a placeable changes nothing (the exe
        // crashes); a dead member is made controllable, not controlled.
        call(&mut w, hero, 815, &[O(a)]);
        assert_eq!(call(&mut w, hero, 624, &[]), [O(a)]);
        call(&mut w, hero, 815, &[O(door)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(a)]);
        w.get_mut(b).unwrap().dead = true;
        call(&mut w, hero, 814, &[O(b), I(0)]);
        call(&mut w, hero, 815, &[O(b)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(a)]);
        assert_eq!(w.get(b).unwrap().state["controllable"], 1);
        // The controlled made uncontrollable: the first of the party controllable and alive
        // (the hero), not the dead.
        call(&mut w, hero, 814, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, 168, &[]), [O(hero)]);
        // SetControllable on a placeable keeps nothing.
        call(&mut w, hero, 814, &[O(door), I(0)]);
        assert!(!w.get(door).unwrap().state.contains_key("controllable"));
        // IsPartyAIEnabled: a creature's; FALSE for anything else.
        assert_eq!(call(&mut w, hero, 787, &[O(a)]), [I(1)]);
        assert_eq!(call(&mut w, hero, 787, &[O(door)]), [I(0)]);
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
