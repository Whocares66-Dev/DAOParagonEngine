//! The follower script commands' handlers (a follower's state, sub-state, lock, approval, the non-party followers, the
//! would-be location), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::Location;
use crate::game::commands::script_commands;
use crate::game::party::approval::{
    for_script_get_follower_approval, for_script_set_follower_approval_description,
    for_script_set_follower_approval_enabled, modify_follower_approval, queue_approval_notice,
};
use crate::game::party::follower_info::{
    for_script_get_follow_party_leader, for_script_get_follower_sub_state, for_script_is_follower_locked,
    for_script_set_follow_party_leader, for_script_set_follower_locked, for_script_set_follower_sub_state,
};
use crate::game::party::membership::{ACTIVE, add_non_party_follower, get_party, in_pool};
use crate::game::party::selection::controlled;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    // Followers.
    pub(crate) fn set_follower_state_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetFollowerState (0x0065E6E0): only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58,
        // the JZs at 0x0065E767 and 0x0065E776: `get_party`); with none, nothing. Before the set it sends online
        // telemetry ('GAME', with 'FJON' for a state not 0 on a creature outside the pool or 'FLEV' for 0 on one in
        // it) for a creature whose tag is not "player" (the `!=` 0x004C0E50 at 0x0065E890) and is a row of the
        // module's party picker table (column 0x88578372, 0x0065E8F9), the tag from its ninth character as the
        // text. `ForScript_SendOnlineTelemetry` (0x0047D4D0 at 0x0065E96A) returns at once with no online service
        // and changes no game state (gui/functions.rs), so it is not kept.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E732
        let state = m.pop_int()?; // CALL 0x00A2F3C0 at 0x0065E750
        if get_party(self.game.world).is_some() {
            // CALL 0x0063B9A0 at 0x0065E9B4
            crate::game::party::membership::script_backend_set_follower_state(&mut self.game, o, state);
        }
        Ok(())
    }

    // GetFollowPartyLeader 0x0065EBC0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_follow_party_leader(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetFollowPartyLeader (0x00632A80, Party.md): the follower map's entry +9; TRUE
        // for a creature with no entry (the backend's default). #34: a new entry is made
        // with it 1 (0x0063A0D5, DAOLib dev/PARTY.md), whoever the creature is. The handler asks only where the client
        // has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EBF8 and 0x0065EBFF: `get_party`); with
        // none, 0 is pushed (`XOR ESI,ESI` at 0x0065EBD5), not the backend's TRUE.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EBD7
        // CALL 0x00632A80 at 0x0065EC06
        let v = get_party(self.game.world).is_some() && for_script_get_follow_party_leader(self.game.world, o);
        m.push(Value::Int(v.into())); // CALL 0x00A2D650 at 0x0065EC15
        Ok(())
    }

    // SetFollowPartyLeader 0x0065EC30: handler (DAOLib dev/script_commands)
    pub(crate) fn set_follow_party_leader(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetFollowPartyLeader (0x00632A20, Party.md): non-zero is 1, written to the
        // follower map's entry, none given to a creature without one. Following itself is
        // the host's to play. The handler writes only where the client has a party (`g_clientExoApp`+0xD0 then its
        // +0x58, the JZs at 0x0065EC83 and 0x0065EC8A: `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EC4E
        let follow = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0065EC6C, SETNZ 0x0065EC94
        if get_party(self.game.world).is_some() {
            for_script_set_follow_party_leader(self.game.world, o, follow); // CALL 0x00632A20 at 0x0065EC99
        }
        Ok(())
    }

    // GetFollowerApproval 0x00661190 (ForScript_GetFollowerApproval 0x006341C0: the approval record of that follower id
    // in the party's list, its approval attribute; 0 for none)
    pub(crate) fn get_follower_approval(&mut self, m: &mut Machine) -> Result<(), String> {
        // Asked only where the client has a party (`GetParty` 0x005D57C0 at 0x006611B3, the JZ at 0x006611BE:
        // `get_party`); with none, the 0 set at 0x006611BA is pushed.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066119B
        let v = if get_party(self.game.world).is_some() {
            for_script_get_follower_approval(self.game.world, o) // CALL 0x006341C0 at 0x006611C4
        } else {
            0
        };
        m.push(Value::Int(v)); // CALL 0x00A2D650 at 0x006611D0
        Ok(())
    }

    // AdjustFollowerApproval 0x006610D0: handler (DAOLib dev/script_commands)
    pub(crate) fn adjust_follower_approval(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // Only where approval is enabled (SetFollowerApprovalEnabled made its record),
        // within -100..100 (0x006311A0, Party.md). bNotify queues the floating approval
        // notice for a pool member, record or not: the interface's, none here. All of it only where the client
        // has a party (`GetParty` 0x005D57C0 at 0x0066112E, the JZ at 0x00661135: `get_party`); with none, nothing.
        // bNotify is popped only for more than 2 arguments (`0066110d CMP argc,2 / JLE`), else it stays 0 (set at
        // 0x006610DD).
        // The handler queues an amount of 0 too; `Notifications::AddApprovalChange` (0x006298F0) adds nothing for
        // it (`Alerts::add_approval_change`), so none is queued here.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006610E5
        let amount = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00661104
        let notify = (if args > 2 { m.pop_int()? } else { 0 }) != 0; // CALL 0x00A2F3C0 at 0x0066111F
        if get_party(self.game.world).is_none() {
            return Ok(());
        }
        modify_follower_approval(self.game.world, o, amount); // CALL 0x006311A0 at 0x00661142
        // IsInPartyPool (0x006316F0 at 0x0066115F): the pool list +0x244.
        if notify && amount != 0 && in_pool(self.game.world, o) {
            queue_approval_notice(self.game.world, o, amount);
        }
        Ok(())
    }

    // SetFollowerApprovalEnabled 0x006611F0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_follower_approval_enabled(&mut self, m: &mut Machine) -> Result<(), String> {
        // Enabled with no record makes one, approval 0 and no description; disabled with
        // one deletes it, its approval and description lost (0x00635960, Party.md). Only where the client has a
        // party (`GetParty` 0x005D57C0 at 0x0066122B, the JZ at 0x00661232: `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006611FE
        let enabled = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0066121C, SETNZ 0x0066123C
        if get_party(self.game.world).is_some() {
            for_script_set_follower_approval_enabled(self.game.world, o, enabled); // CALL 0x00635960 at 0x00661243
        }
        Ok(())
    }

    // SetFollowerApprovalDescription 0x00661250 (ForScript_SetFollowerApprovalDescription 0x00631290: the record of
    // that follower id gets the description; none, nothing)
    pub(crate) fn set_follower_approval_description(&mut self, m: &mut Machine) -> Result<(), String> {
        // Only where the client has a party (`GetParty` 0x005D57C0 at 0x006612BA, the JZ at 0x006612C3: `get_party`);
        // with none, nothing. The int is the LocString's string reference (0x004D1C70 at 0x006612CE).
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066127F
        let strref = m.pop_int()?; // CALL 0x00A2F3C0 at 0x006612AB
        if get_party(self.game.world).is_some() {
            // CALL 0x00631290 at 0x006612E7
            for_script_set_follower_approval_description(self.game.world, o, strref as u32);
        }
        Ok(())
    }

    // AddNonPartyFollower 0x00661370: handler (DAOLib dev/script_commands)
    pub(crate) fn add_non_party_follower(&mut self, m: &mut Machine) -> Result<(), String> {
        // AddNonPartyFollower (0x006342E0, called at 0x006613B0 only where the client has a party: `GetParty`
        // 0x005D57C0 at 0x006613A0, the JZ at 0x006613A7, `get_party`; with none, the 0 set at 0x00661385 is pushed and
        // nothing changes), Party.md): a creature in neither the list nor the party pool is added, UpdateAILevel run on
        // it (0x00634347), its LOD class +0x240 made 0 (the party's, read where the band pass lists its candidates: a
        // member of the list is class 0) and it is made active if IsActive says it is not (0x0063436E); TRUE. Else
        // FALSE. The party's slot +0x64 is a no-op.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00661387
        // The LOD class +0x240 = 0 (`MOV [ESI+0x240],0` at 0x00634352) is the list's membership: the band pass reads a
        // member of it as class 0 (performer.rs), so there is no field to write.
        // CALL 0x006342E0 at 0x006613B0
        let added = get_party(self.game.world).is_some() && add_non_party_follower(&mut self.game, o);
        m.push(Value::Int(added.into())); // CALL 0x00A2D650 at 0x006613BE
        Ok(())
    }

    // RemoveNonPartyFollower 0x006613E0: handler (DAOLib dev/script_commands)
    pub(crate) fn remove_non_party_follower(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveNonPartyFollower (0x00631E00, membership.rs), only where the client has a party (`GetParty` 0x005D57C0
        // at 0x0066140B, the JZ at 0x00661412: `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006613F3
        if get_party(self.game.world).is_none() {
            return Ok(());
        }
        // CALL 0x00631E00 at 0x0066141A
        crate::game::party::membership::for_script_remove_non_party_follower(self.game.world, o);
        Ok(())
    }

    pub(crate) fn add_to_party(&mut self, m: &mut Machine) -> Result<(), String> {
        // AddToParty (oCreatureToAdd, oPlayer), registered by the exe and commented out of
        // script.ldf; its second object is popped and never used. SetFollowerState(o,
        // ACTIVE) (0x0065E560, DAOLib dev/PARTY.md), only where the client has a party
        // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5A3 and 0x0065E5AA:
        // `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E56D
        m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E58C
        if get_party(self.game.world).is_some() {
            // CALL 0x0063B9A0 at 0x0065E5B2
            crate::game::party::membership::script_backend_set_follower_state(&mut self.game, o, ACTIVE);
        }
        Ok(())
    }

    pub(crate) fn remove_from_party(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveFromParty (oCreature): SetFollowerState(oCreature, INVALID) (0x0065E5C0 to
        // 0x0063B9A0, 0x0065E5FF checked by lib-agent-2), only where the client has a party
        // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5F3 and 0x0065E5FA:
        // `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E5D3
        if get_party(self.game.world).is_some() {
            // CALL 0x0063B9A0 at 0x0065E602
            crate::game::party::membership::script_backend_set_follower_state(&mut self.game, o, 0);
        }
        Ok(())
    }

    // GetFollowerWouldBeLocation 0x00666650: handler (DAOLib dev/script_commands)
    pub(crate) fn get_follower_would_be_location(&mut self, m: &mut Machine) -> Result<(), String> {
        // #34: GetFollowerWouldBeLocation (0x00632640 to 0x00760810(..., arrival 0), DAOLib
        // dev/PARTY.md): its slot of the walking formation about the controlled creature
        // (follow.rs's `get_follower_would_be_location`), on free ground by the host's walk grid
        // (`Data::free_formation_spot`: the cleanup the exe's `SlotLocation` makes, CALL 0x00632BB0 at 0x006666D5).
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066668E
        let leader = controlled(self.game.world.party_state());
        let data = self.game.tables();
        // The free-cell cleanup is `SlotLocation`'s `NearestFree` (CALL 0x0073E7F0 at 0x00760703, in
        // `WouldBeLocation`).
        let ground = |spot: Vec3, toward: Vec3| data.free_formation_spot(spot, toward);
        // CALL 0x00632BB0 at 0x006666D5, which calls 0x00632640 at 0x00632BCD, which calls
        // `PartyFollow::WouldBeLocation` (CALL 0x00760810 at 0x00632691; 0x0073E370 at 0x0076092B).
        let spot = crate::game::party::follow::get_follower_would_be_location(&mut self.game, o, leader, Some(&ground));
        // The location is the controlled creature's area and orientation vector (+0x254, +0x130: `MOVAPS` at
        // 0x00666725, 0x0066672C) at the spot; where the exe answered false, the default `CScriptLocation` (0x007ABD00,
        // 0x006666F6).
        let l = match (self.game.world.place(leader), spot) {
            (Some(l), Some(spot)) => Location {
                area: l.area,
                position: spot,
                ..Location::default()
            }
            .with_vector(l.orientation),
            _ => Location::empty(), // CALL 0x007ABD00 at 0x006666F6
        };
        let v = script_commands::location_value(l);
        m.push(v);
        Ok(())
    }

    /// GetFollowerSubState (`ScriptCommand::GETFOLLOWERSUBSTATE` 0x0065E9E0 over
    /// `ScriptBackend::ForScript_GetFollowerSubState` 0x006328E0, Party.md): the object popped (CALL 0x00A2F6D0 at
    /// 0x0065E9F7); the follower map's entry +4, 0 for a creature with no entry (not in the pool, or not a creature
    /// at all). Asked only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EA18
    /// and 0x0065EA1F: `get_party`); with none, 0 is pushed (`XOR ESI,ESI` at 0x0065E9F5).
    pub(crate) fn get_follower_sub_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = if get_party(self.game.world).is_some() {
            for_script_get_follower_sub_state(self.game.world, o) // 0x006328E0
        } else {
            0
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// IsFollowerLocked (`ScriptCommand::ISFOLLOWERLOCKED` 0x0065EAD0 over `ScriptBackend::ForScript_IsFollowerLocked`
    /// 0x006329B0, Party.md): the object popped (CALL 0x00A2F6D0 at 0x0065EAE7); the follower map's entry +8, 0 for a
    /// creature with no entry. Asked only where the client has a party (the JZs at 0x0065EB08 and 0x0065EB0F:
    /// `get_party`); with none, 0 is pushed (`XOR ESI,ESI` at 0x0065EAE5).
    pub(crate) fn is_follower_locked(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = if get_party(self.game.world).is_some() {
            i32::from(for_script_is_follower_locked(self.game.world, o)) // 0x006329B0
        } else {
            0
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// SetFollowerSubState (`ScriptCommand::SETFOLLOWERSUBSTATE` 0x0065EA50 over
    /// `ScriptBackend::ForScript_SetFollowerSubState` 0x00632880, Party.md): the object and the int popped (CALLs at
    /// 0x0065EA6E and 0x0065EA8C); any int, as given, written to the follower map's entry, with no event; a creature
    /// with no entry is given none. Written only where the client has a party (the JZs at 0x0065EAA3 and 0x0065EAAA:
    /// `get_party`); with none, nothing.
    pub(crate) fn set_follower_sub_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if get_party(self.game.world).is_some() {
            for_script_set_follower_sub_state(self.game.world, o, v); // CALL 0x00632880 at 0x0065EAB5
        }
        Ok(())
    }

    /// SetFollowerLocked (`ScriptCommand::SETFOLLOWERLOCKED` 0x0065EB40 over
    /// `ScriptBackend::ForScript_SetFollowerLocked` 0x00632950, Party.md): the object and the int popped (CALLs at
    /// 0x0065EB5E and 0x0065EB7C); whether the int is not 0 written to the follower map's entry, with no event; a
    /// creature with no entry is given none. A locked follower's state is not to be changed by the player through the
    /// interface (its doc comment); scripts may still change it. Written only where the client has a party (the JZs
    /// at 0x0065EB93 and 0x0065EB9A: `get_party`); with none, nothing.
    pub(crate) fn set_follower_locked(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if get_party(self.game.world).is_some() {
            // SETNZ 0x0065EBA4, CALL 0x00632950 at 0x0065EBA9
            for_script_set_follower_locked(self.game.world, o, v != 0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::ai::tactics::party_tactics::PartyTactics;
    use crate::game::commands::Location;
    use crate::game::party::approval::APPROVAL;
    use crate::game::party::follower_info::{for_script_get_follow_party_leader, for_script_set_follow_party_leader};
    use crate::game::party::membership::{
        ACTIVE, AVAILABLE, SUSPENDED, UNAVAILABLE, follower_state, get_party, in_party, in_pool, members, pool,
        set_follower_state,
    };
    use crate::game::party::selection::{controlled, set_selection};
    use crate::game::party::tests_support::{
        approval_of, approval_rows, approving, hero_and_follower, non_party_followers,
    };
    use crate::gui::interface_queues::take_approval_notices;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_NON_PARTY_FOLLOWER, ADD_TACTIC_PRESET_ID, ADD_TO_PARTY, ADJUST_FOLLOWER_APPROVAL, END_HEARTBEAT,
        GET_AUTO_LEVEL_FOLLOWERS, GET_FOLLOW_PARTY_LEADER, GET_FOLLOWER_APPROVAL, GET_FOLLOWER_STATE,
        GET_FOLLOWER_SUB_STATE, GET_FOLLOWER_WOULD_BE_LOCATION, GET_MAIN_CONTROLLED, GET_NUM_TACTICS, GET_PARTY_LEADER,
        GET_PARTY_LIST, GET_PARTY_POOL_LIST, GET_PARTY_SIZE, GET_TACTIC_COMMAND, INIT_HEARTBEAT, IS_CONTROLLED,
        IS_FOLLOWER, IS_FOLLOWER_LOCKED, IS_PARTY_AI_ENABLED, IS_TACTIC_ENABLED, REMOVE_FROM_PARTY,
        REMOVE_NON_PARTY_FOLLOWER, SET_CONTROLLABLE, SET_FOLLOW_PARTY_LEADER, SET_FOLLOWER_APPROVAL_DESCRIPTION,
        SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_LOCKED, SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE, SET_GROUP_ID,
        SET_NUM_TACTICS, SET_PRIMARY_CONTROLLED,
    };
    use crate::scripting::commands::party::tests_support::tests::{adjust_approval_on, approving_follower, record_ids};
    use crate::scripting::contract_tests::{Ran, call_counted};
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::call;
    use crate::world::World;
    use crate::world::objects::script_commands::OBJECTS;
    use crate::world::state::object::ObjectType;

    /// `command` run by the hero over `cells` (the first on top) with `args` arguments.
    fn run(w: &mut World, command: u16, args: u8, cells: &[Value]) -> Ran {
        let hero = w.hero();
        call_counted(w, hero, command, args, cells)
    }

    /// The client's party destroyed: the handlers' `get_party` answers none.
    fn without_party(w: &mut World) {
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(w), None);
    }

    /// A creature of the module, outside the pool.
    fn newcomer(w: &mut World, tag: &str) -> u32 {
        w.add(ObjectType::Creature, tag, "", w.module(), Vec3::ZERO)
    }

    /// The follower map's entry of `o`: (sub-state, locked, follows the leader), none without one.
    fn entry(w: &World, o: u32) -> Option<(i32, bool, bool)> {
        crate::game::party::follower_info::record(w, o).map(|r| (r.sub_state, r.locked, r.follows_leader))
    }

    /// With no client party the follower map is neither read nor written, though the pool member's entry stays as it
    /// was set: GetFollowerSubState (0x0065E9E0: the JZs at 0x0065EA18 and 0x0065EA1F skip 0x006328E0),
    /// IsFollowerLocked (0x0065EAD0: 0x0065EB08 and 0x0065EB0F skip 0x006329B0) and GetFollowPartyLeader (0x0065EBC0:
    /// 0x0065EBF8 and 0x0065EBFF skip 0x00632A80) push the 0 set up front (`XOR ESI,ESI` at 0x0065E9F5, 0x0065EAE5 and
    /// 0x0065EBD5, not the backend's TRUE, for a following pool member and a creature with no entry alike);
    /// SetFollowerSubState (0x0065EA50: 0x0065EAA3 and 0x0065EAAA skip 0x00632880), SetFollowerLocked (0x0065EB40:
    /// 0x0065EB93 and 0x0065EB9A skip 0x00632950) and SetFollowPartyLeader (0x0065EC30: 0x0065EC83 and 0x0065EC8A skip
    /// 0x00632A20) write nothing. The backend itself still answers as before (the follow's update reads it with no such
    /// check).
    #[test]
    fn follower_map_commands_with_no_party_read_0_and_write_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = newcomer(&mut w, "o");
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(3)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]), [I(1)]);
        let hero_entry = entry(&w, hero);
        without_party(&mut w);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for o in [f, hero, outside, OBJECT_INVALID] {
            for command in [GET_FOLLOWER_SUB_STATE, IS_FOLLOWER_LOCKED, GET_FOLLOW_PARTY_LEADER] {
                assert_eq!(call(&mut w, hero, command, &[O(o)]), [I(0)], "{command} {o}");
            }
        }
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(9)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(hero), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(hero), I(0)]);
        assert_eq!(entry(&w, f), Some((3, true, false)));
        assert_eq!(entry(&w, hero), hero_entry);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert!(for_script_get_follow_party_leader(&w, outside));
    }

    /// 0x0065EA50 with a client party hands the object popped first (0x0065EA6E) and the int popped second (0x0065EA8C)
    /// to 0x00632880 (the CALL at 0x0065EAB5): the pool member's sub-state is the int as given, negative or large, the
    /// last one set; only the creature named is written. 0x0065E9E0 only reads: asked twice it answers the same, and
    /// the follower state and the pool stay.
    #[test]
    fn set_follower_sub_state_0x0065ea50_sets_the_int_as_given_with_a_party() {
        let (mut w, hero, f) = hero_and_follower();
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for v in [7, -4, i32::MAX, 0, -7] {
            call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(v)]);
            for _ in 0..2 {
                assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(v)]);
            }
        }
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(0)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// 0x0065EA50 on a creature outside the pool: 0x00632880 finds no entry and makes none (0x006328C3), so nothing is
    /// kept for it and it is not brought into the pool.
    #[test]
    fn set_follower_sub_state_0x0065ea50_gives_a_creature_outside_the_pool_no_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = newcomer(&mut w, "f");
        let before = (pool(&w), members(&w), follower_state(&w, f));
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(6)]).is_empty());
        assert_eq!(entry(&w, f), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// A failed pop fails the script (-0x27F) and nothing is written: IsFollowerLocked (0x0065EAD0, StackPopObject at
    /// 0x0065EAE7, `MOV EAX,0xFFFFFD81` at 0x0065EAF0) and GetFollowPartyLeader (0x0065EBC0, 0x0065EBD7, 0x0065EBE0)
    /// with no object on top or a cell that is no object; SetFollowerLocked (0x0065EB40, the object at 0x0065EB5E, the
    /// int at 0x0065EB7C, -0x27F at 0x0065EB67) and SetFollowPartyLeader (0x0065EC30, 0x0065EC4E, 0x0065EC6C,
    /// 0x0065EC57) with no object on top, an int where the object goes, or no int beneath it.
    #[test]
    fn follower_map_commands_fail_the_script_without_their_arguments() {
        let (mut w, hero, f) = hero_and_follower();
        let getter = [vec![], vec![I(f as i32)], vec![F(1.0)]];
        let setter = |v: i32| {
            [
                vec![],
                vec![I(f as i32), I(v)],
                vec![O(f)],
                vec![O(f), F(v as f32)],
                vec![I(v), O(f)],
            ]
        };
        let rows = (getter.iter().map(|c| (IS_FOLLOWER_LOCKED, 1, c.clone())))
            .chain(getter.iter().map(|c| (GET_FOLLOW_PARTY_LEADER, 1, c.clone())))
            .chain(setter(1).into_iter().map(|c| (SET_FOLLOWER_LOCKED, 2, c)))
            .chain(setter(0).into_iter().map(|c| (SET_FOLLOW_PARTY_LEADER, 2, c)));
        for (command, args, cells) in rows {
            let ran = run(&mut w, command, args, &cells);
            assert!(!ran.ok(), "{command} {cells:?}");
            assert_eq!(
                entry(&w, f).map(|e| (e.1, e.2)),
                Some((false, true)),
                "{command} {cells:?}"
            );
        }
    }

    /// IsFollowerLocked (0x0065EAD0) and GetFollowPartyLeader (0x0065EBC0) pop their object alone and push one int over
    /// the cell beneath it (StackPushInteger at 0x0065EB25 and 0x0065EC15), 0 or 1 (`MOVZX ESI,AL` at 0x0065EC0B).
    #[test]
    fn follower_map_getters_pop_the_object_alone() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert_eq!(run(&mut w, IS_FOLLOWER_LOCKED, 1, &[O(f), I(5)]).stack, [I(5), I(1)]);
        for (follow, answer) in [(false, 0), (true, 1)] {
            for_script_set_follow_party_leader(&mut w, f, follow);
            assert_eq!(
                run(&mut w, GET_FOLLOW_PARTY_LEADER, 1, &[O(f), I(5)]).stack,
                [I(5), I(answer)]
            );
        }
    }

    /// The setters answer 0 (`XOR EAX,EAX`) and push nothing, with a party and without one: their arguments are popped
    /// and the cell beneath them stays. SetFollowerSubState (0x0065EABA), SetFollowerLocked (0x0065EBAE),
    /// SetFollowPartyLeader (0x0065EC9E), AddToParty (0x0065E5B7), RemoveFromParty (0x0065E607) and SetFollowerState
    /// (0x0065E9B9).
    #[test]
    fn follower_setters_pop_their_arguments_and_push_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        for party in [true, false] {
            if !party {
                without_party(&mut w);
            }
            let g = newcomer(&mut w, "g");
            for (command, args, cells) in [
                (SET_FOLLOWER_SUB_STATE, 2, vec![O(f), I(4)]),
                (SET_FOLLOWER_LOCKED, 2, vec![O(f), I(1)]),
                (SET_FOLLOW_PARTY_LEADER, 2, vec![O(f), I(0)]),
                (ADD_TO_PARTY, 2, vec![O(g), O(hero)]),
                (REMOVE_FROM_PARTY, 1, vec![O(f)]),
                (SET_FOLLOWER_STATE, 2, vec![O(f), I(AVAILABLE)]),
            ] {
                let mut cells = cells;
                cells.push(I(5));
                let ran = run(&mut w, command, args, &cells);
                assert!(ran.ok(), "{command} {party}: {:?}", ran.result);
                assert_eq!(ran.stack, [I(5)], "{command} {party}");
            }
        }
    }

    /// RemoveNonPartyFollower (0x006613F3): one object popped, nothing pushed; the cell beneath stays. The pop failing
    /// (0x006613FC: an empty stack, an int where the object is) is 0xFFFFFD81, an error; the list stays.
    #[test]
    fn remove_non_party_follower_0x006613e0_pops_one_object() {
        let (mut w, _, dogs) = non_party_followers(1);
        assert!(!run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[]).ok());
        assert!(!run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[I(dogs[0] as i32)]).ok());
        assert_eq!(w.party_state().membership.non_party(), dogs);
        let ran = run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[O(dogs[0]), I(7)]);
        assert!(ran.ok(), "{:?}", ran.result);
        assert_eq!(ran.stack, [I(7)]);
        assert!(w.party_state().membership.non_party().is_empty());
    }

    /// 0x0066140B-0x00661412: with no party ForScript_RemoveNonPartyFollower is not called: the follower stays listed,
    /// its LOD class and unavailable levels kept; the command answers 0.
    #[test]
    fn remove_non_party_follower_0x006613e0_removes_nothing_with_no_party() {
        use crate::rendering::model_lod_level::{LOD_CLASS_PARTY, forced_unavailable_levels};
        let (mut w, _, dogs) = non_party_followers(1);
        let dog = dogs[0];
        w.model_state_mut(dog).unwrap().unavailable_levels = forced_unavailable_levels(2);
        without_party(&mut w);
        let ran = run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[O(dog)]);
        assert!(ran.ok(), "{:?}", ran.result);
        assert!(ran.stack.is_empty());
        assert_eq!(w.party_state().membership.non_party(), [dog]);
        let c = w.model_state(dog).unwrap();
        assert_eq!(c.lod_class, LOD_CLASS_PARTY);
        assert_eq!(c.unavailable_levels, forced_unavailable_levels(2));
    }

    /// 0x00631E19: a pool member, a placeable, OBJECT_INVALID and an id of nothing are not in the list: nothing
    /// changes.
    #[test]
    fn remove_non_party_follower_0x006613e0_leaves_ids_not_listed() {
        let (mut w, hero, dogs) = non_party_followers(1);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        let class = w.model_state(hero).unwrap().lod_class;
        for o in [hero, thing, OBJECT_INVALID, 9999] {
            assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]).is_empty(), "{o}");
            assert_eq!(w.party_state().membership.non_party(), dogs, "{o}");
        }
        assert_eq!(w.model_state(hero).unwrap().lod_class, class);
    }

    /// AdjustFollowerApproval(bNotify) queues the notice for a pool member, record or not, with the raw amount, past
    /// the clamp (0x0066115F-0x00661182); a creature outside the pool gets none (Party.md), nor does bNotify 0
    /// (0x00661147-0x0066114C), though the approval changes, nor an amount of 0. Each call is its own notice, in order:
    /// the merging is AddApprovalChange's (0x006298F0), which takes them one at a time.
    #[test]
    fn approval_notices() {
        let mut w = World::default();
        let hero = w.hero();
        let f = newcomer(&mut w, "f");
        let stranger = newcomer(&mut w, "s");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
        // No record: nothing changes, the notice is queued all the same. No notify, no zero amount: none.
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(0), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(stranger), I(9), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert_eq!(crate::gui::interface_queues::approval_notices_told(&w), [(f, 5)]);
        // The raw amount past the clamp, each call queued as it came.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(200), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-205), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(8), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(8 - APPROVAL)]);
        assert_eq!(take_approval_notices(&mut w), [(f, 5), (f, 200), (f, -205)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x006610E5-0x0066110B: the object then the amount; either pop failing is 0xFFFFFD81, an error, and nothing
    /// changes.
    #[test]
    fn adjustfollowerapproval_0x006610d0_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, hero, f) = approving_follower();
        // Nothing on the stack: the object's pop fails.
        let (r, _) = adjust_approval_on(&mut w, &[], 3);
        assert!(r.is_err());
        // The object alone: the amount's pop fails.
        let (r, _) = adjust_approval_on(&mut w, &[O(f)], 2);
        assert!(r.is_err());
        // An int where the object is popped first.
        let (r, _) = adjust_approval_on(&mut w, &[I(1), O(f), I(5)], 3);
        assert!(r.is_err());
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x0066110D `CMP argc,2 / JLE`: with 2 arguments bNotify is not popped and stays 0 (0x006610DD): the approval
    /// changes, no notice; with 3 its pop failing is the error.
    #[test]
    fn adjustfollowerapproval_0x006610d0_bnotify_is_popped_only_past_two_arguments() {
        let (mut w, hero, f) = approving_follower();
        let (r, stack) = adjust_approval_on(&mut w, &[I(5), O(f)], 2);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(5)]);
        assert!(take_approval_notices(&mut w).is_empty(), "bNotify 0 by default");
        // Three arguments, the third missing: StackPopInteger fails.
        let (r, _) = adjust_approval_on(&mut w, &[I(5), O(f)], 3);
        assert!(r.is_err());
    }

    /// 0x00661142 `ModifyFollowerApproval(id, amount)`: an enabled follower's approval moves by the amount within
    /// -APPROVAL..APPROVAL; one with approval not enabled keeps 0.
    #[test]
    fn adjustfollowerapproval_0x006610d0_modifies_an_enabled_followers_approval_within_its_range() {
        let (mut w, hero, f) = approving_follower();
        let g = newcomer(&mut w, "g");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(AVAILABLE)]);
        for (amount, approval) in [(30, 30), (-45, -15), (500, APPROVAL), (-500, -APPROVAL)] {
            call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(amount), I(0)]);
            assert_eq!(
                call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]),
                [I(approval)],
                "{amount}"
            );
        }
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(10), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(g)]), [I(0)]);
    }

    /// 0x0066123C `SETNZ`: any non-zero int (-1, 2) enables; a follower with no record gets one at 0, one with a record
    /// keeps it and its approval.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_enabling_makes_a_record_at_0_or_keeps_one() {
        let (mut w, hero, f) = approving(30);
        let g = newcomer(&mut w, "g");
        let h = newcomer(&mut w, "h");
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(-1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(h), I(2)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(record_ids(&w), [f as i32, g as i32, h as i32]);
        assert_eq!(
            approval_of(&mut w, hero, f),
            [I(30)],
            "a kept record keeps its approval"
        );
        assert_eq!(approval_of(&mut w, hero, g), [I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(h), I(7), I(0)]);
        assert_eq!(approval_of(&mut w, hero, h), [I(7)], "the new record takes adjustments");
    }

    /// 0x00661243 with 0: the record is deleted; GetFollowerApproval answers 0 and AdjustFollowerApproval no longer
    /// changes it.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_disabling_deletes_the_record() {
        let (mut w, hero, f) = approving(30);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        assert!(record_ids(&w).is_empty());
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        // Enabled again, the record starts over at 0.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    }

    /// The follower's record gets the strref as its description (the LocString copied into +0x78,
    /// 0x0063134B..0x00631382); a second call replaces it: the last strref given is kept. Only the description changes:
    /// the record's approval and its place in the list stay, and only the named follower's record changes (the walk
    /// stops at the id equal to the one given, 0x0063130C).
    #[test]
    fn set_follower_approval_description_0x00631290_writes_the_named_records_description() {
        let (mut w, hero, f) = approving(-40);
        let g = newcomer(&mut w, "g");
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(25), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert_eq!(approval_rows(&w), [(f as i32, -40, Some(1234)), (g as i32, 25, None)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(6)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-40)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(25)]);
        assert_eq!(approval_rows(&w), [(f as i32, -40, Some(6)), (g as i32, 25, Some(5))]);
    }

    /// A record kept for an id no creature has is in the exe's list (+0x300) too: the match at 0x0063130C finds it and
    /// its description is written, its approval and place kept.
    #[test]
    fn set_follower_approval_description_0x00631290_reaches_an_unplaced_record() {
        let (mut w, hero, f) = approving(10);
        let none: i32 = 9999;
        assert!(w.get(none as u32).is_none());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(none as u32), I(1)]);
        call(
            &mut w,
            hero,
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            &[O(none as u32), I(88)],
        );
        assert_eq!(approval_rows(&w), [(f as i32, 10, None), (none, 0, Some(88))]);
    }

    /// ISPARTYAIENABLED (0x0066AC60): `PartyTactics::Of` (0x007AD0D0) finds tactics for a pool member, active or at
    /// camp, and its Enabled byte (+0x5C, read at 0x0066AC96) is pushed as 1 while the AI is on. A creature removed
    /// from the pool has no tactics, so 0 though its AI was never switched off; joining again gives 1.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_1_for_a_pool_member_with_ai_on() {
        let mut w = World::default();
        let hero = w.hero();
        let active = newcomer(&mut w, "a");
        let camp = newcomer(&mut w, "c");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(1)], "creature {o}");
        }
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(active)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(active)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(active)]), [I(1)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60) pops one object (0x0066AC6F) and pushes one int (0x0066ACA5); asking changes
    /// neither the switch nor the creature's place in the party.
    #[test]
    fn ispartyaienabled_0x0066ac60_pushes_one_int_and_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = newcomer(&mut w, "f");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        PartyTactics::of_mut(&mut w, f).unwrap().set_party_ai(false);
        let state = follower_state(&w, f);
        for _ in 0..2 {
            assert_eq!(run(&mut w, IS_PARTY_AI_ENABLED, 1, &[O(f), I(5)]).stack, [I(5), I(0)]);
        }
        assert!(!PartyTactics::of(&w, f).is_some_and(|t| t.party_ai()));
        assert_eq!(follower_state(&w, f), state);
        assert!(in_pool(&w, f));
    }

    #[test]
    fn followers_join_lead_and_approve() {
        let mut w = World::default();
        let hero = w.hero();
        let f = newcomer(&mut w, "follower");
        let party = |w: &mut World| call(w, hero, GET_PARTY_LIST, &[O(hero)]);
        assert_eq!(party(&mut w), [Value::array(OBJECTS, vec![O(hero)])]);
        // GETPARTYSIZE counts the same list.
        assert_eq!(call(&mut w, hero, GET_PARTY_SIZE, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)]);
        // Not a member, still controlled (#34: SetSelection takes any creature); then back.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(f)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(hero)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(hero)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // The hero is ACTIVE from the start (RewardXP's "is party member"); a follower INVALID
        // until set.
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(ACTIVE)]);
        assert_eq!(party(&mut w), [Value::array(OBJECTS, vec![O(hero), O(f)])]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(f)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(f)]), [I(1)]);
        // Control doesn't move the leader (#34).
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(hero)]);
        // Leaving the party gives control back; it stays in the pool.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        assert_eq!(
            call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
            [Value::array(OBJECTS, vec![O(hero), O(f)])]
        );
        // Approval moves only once enabled, within -100..100, and is lost when disabled.
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(150), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        // Disabling then enabling again: approval 0 and no description.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-30), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-30)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-30)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert_eq!(crate::game::party::approval::approval_records(&w)[0].description, None);
        // Following outside the party: not for one in the pool; out of it, added and made
        // active. Removed, it stays active.
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        w.activity_mut(f).unwrap().active = false;
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(1)]);
        assert!(w.activity(f).unwrap().active);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(f)]);
        assert!(w.party_state().membership.non_party().is_empty());
        assert!(w.activity(f).unwrap().active);
        // The heartbeat is kept until ended.
        call(&mut w, hero, INIT_HEARTBEAT, &[O(f), F(2.0)]);
        assert_eq!(w.creature_data(f).heartbeat, Some(2.0));
        call(&mut w, hero, END_HEARTBEAT, &[O(f)]);
        assert_eq!(w.creature_data(f).heartbeat, None);
    }

    #[test]
    fn sub_state_locked_following_and_control() {
        let mut w = World::default();
        let hero = w.hero();
        let a = newcomer(&mut w, "a");
        let b = newcomer(&mut w, "b");
        // Out of the pool, it has no follower entry: nothing is kept, the getters answer 0, and
        // GetFollowPartyLeader TRUE (Party.md).
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(4)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(a)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
        // In the pool, the sub-state and the lock round-trip.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(a)]), [I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(1)]);
        // A new follower-map entry follows (#34: made with 1, 0x0063A0D5), in the party or not,
        // until told not to.
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(0)]);
        // The primary controlled made uncontrollable gives control to the next controllable.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(b), I(0)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // SetPrimaryControlled makes it controllable again.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(b)]);
        assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(0)]);
    }

    /// AddToParty (0x0065E560) with the client's party: SetFollowerState(o, ACTIVE) (`PUSH 0x1` at 0x0065E5AF, CALL
    /// 0x0063B9A0 at 0x0065E5B2): a creature outside the pool joins the pool and the active party, ACTIVE; a pool
    /// member out of the active party (AVAILABLE) is brought back into it.
    #[test]
    fn add_to_party_0x0065e560_makes_an_active_member() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(!in_party(&w, f));
        call(&mut w, hero, ADD_TO_PARTY, &[O(f), O(hero)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        let g = newcomer(&mut w, "g");
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
        assert_eq!(follower_state(&w, g), ACTIVE);
        assert!(in_pool(&w, g));
        assert!(in_party(&w, g));
        assert_eq!(members(&w), [hero, f, g]);
    }

    /// 0x0065E560 acts on the first object popped (0x0065E56D into [ESP], passed at 0x0065E5AC); the second
    /// (0x0065E58C, [ESP+4]) is never read: whatever it is, only the first joins, and the second is left as it was.
    #[test]
    fn add_to_party_0x0065e560_uses_the_first_object_only() {
        let mut w = World::default();
        let hero = w.hero();
        let g = newcomer(&mut w, "g");
        let h = newcomer(&mut w, "h");
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(h)]);
        assert!(in_party(&w, g));
        assert!(!in_pool(&w, h));
        assert_eq!(follower_state(&w, h), 0);
        let k = newcomer(&mut w, "k");
        call(&mut w, hero, ADD_TO_PARTY, &[O(k), O(OBJECT_INVALID)]);
        assert!(in_party(&w, k));
        assert_eq!(members(&w), [hero, g, k]);
    }

    /// With no client party SetFollowerState is skipped: AddToParty (0x0065E560: the JZs at 0x0065E5A3 and 0x0065E5AA)
    /// leaves a newcomer outside the pool and the party, RemoveFromParty (0x0065E5C0: 0x0065E5F3 and 0x0065E5FA) leaves
    /// a member ACTIVE in the pool, and SetFollowerState's handler (0x0065E6E0: the JZs to 0x0065E9B9 at 0x0065E767 and
    /// 0x0065E776) does both.
    #[test]
    fn party_state_commands_do_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let g = newcomer(&mut w, "g");
        without_party(&mut w);
        let pool_before = pool(&w);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert!(in_pool(&w, f));
        assert_eq!(follower_state(&w, g), 0);
        assert!(!in_pool(&w, g));
        assert!(!in_party(&w, g));
        assert_eq!(pool(&w), pool_before);
    }

    /// RemoveFromParty (0x0065E5C0) with the client's party: SetFollowerState(o, 0) (`PUSH 0x0` at 0x0065E5FF, CALL
    /// 0x0063B9A0 at 0x0065E602): a member not the sole one leaves the active party and the pool, its state 0; a pool
    /// member outside the active party (AVAILABLE) leaves the pool too, state 0's `Remove` answering true for it.
    #[test]
    fn remove_from_party_0x0065e5c0_takes_a_member_out_of_party_and_pool() {
        for parked in [false, true] {
            let (mut w, hero, f) = hero_and_follower();
            if parked {
                set_follower_state(&mut w, f, AVAILABLE);
                assert!(in_pool(&w, f));
            }
            call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
            assert!(!in_party(&w, f));
            assert!(!in_pool(&w, f));
            assert_eq!(follower_state(&w, f), 0);
            assert_eq!(members(&w), [hero]);
            assert_eq!(pool(&w), [hero]);
        }
    }

    /// 0x0065E5C0 through SetFollowerState's refusals: the hero never leaves the pool (`RemoveFromPartyPool`
    /// 0x0063B8B0), and the active party's sole member stays in it (`CCParty::Remove` 0x006377E0).
    #[test]
    fn remove_from_party_0x0065e5c0_keeps_the_hero_and_the_sole_member() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
        assert!(in_pool(&w, hero));
        assert_eq!(pool(&w), [hero, f]);

        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(members(&w), [hero]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
        assert!(in_party(&w, hero));
    }

    /// SetFollowerState's handler (0x0065E6E0) pops the object (0x0065E732), then the state (0x0065E750), and with the
    /// client's party calls `ScriptBackend::SetFollowerState` with both (CALL 0x0063B9A0 at 0x0065E9B4), the state as
    /// given: ACTIVE puts a newcomer in the pool and the active party, AVAILABLE parks a member in the pool, and 0 then
    /// takes it out of the pool.
    #[test]
    fn set_follower_state_0x0065e6e0_passes_the_state_as_given() {
        let mut w = World::default();
        let hero = w.hero();
        let g = newcomer(&mut w, "g");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
        assert_eq!(follower_state(&w, g), ACTIVE);
        assert!(in_pool(&w, g));
        assert_eq!(members(&w), [hero, g]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(AVAILABLE)]);
        assert_eq!(follower_state(&w, g), AVAILABLE);
        assert!(in_pool(&w, g));
        assert!(!in_party(&w, g));
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(0)]);
        assert!(!in_pool(&w, g));
        assert_eq!(follower_state(&w, g), 0);
        assert_eq!(members(&w), [hero]);
    }

    /// 0x0065E6E0's telemetry branch (the pool join 'FJON' and leave 'FLEV' kinds) always ends at the call
    /// (0x0065E9A8): a join and a leave by the script leave the party just as `ScriptBackend::SetFollowerState` alone
    /// does.
    #[test]
    fn set_follower_state_0x0065e6e0_ends_as_set_follower_state_alone() {
        let ends = |states: &[i32], by_script: bool| {
            let mut w = World::default();
            let hero = w.hero();
            let g = newcomer(&mut w, "g");
            for &s in states {
                if by_script {
                    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(s)]);
                } else {
                    set_follower_state(&mut w, g, s);
                }
            }
            (members(&w), pool(&w), follower_state(&w, g), in_pool(&w, g))
        };
        for states in [&[ACTIVE][..], &[ACTIVE, 0], &[AVAILABLE], &[ACTIVE, AVAILABLE, ACTIVE]] {
            assert_eq!(ends(states, true), ends(states, false), "states {states:?}");
        }
    }

    #[test]
    fn unavailable_and_suspended_followers_stay_in_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let jowan = newcomer(&mut w, "bhm100cr_jowan");
        let lily = newcomer(&mut w, "bhm200cr_lily");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(ACTIVE)]);
        // JOWAN_BETRAYED: both UNAVAILABLE, out of the party, in its pool still; one SUSPENDED
        // alike. LOADING (6) changes nothing; INVALID takes it out of the pool.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(UNAVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(SUSPENDED)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(
            call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
            [Value::array(OBJECTS, vec![O(hero), O(jowan), O(lily)])]
        );
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(6)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(lily)]), [I(SUSPENDED)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(0)]);
        assert_eq!(pool(&w), [hero, lily]);
    }

    #[test]
    fn a_follower_joining_the_active_party_takes_the_party_group() {
        // #68: Alistair's template is GROUP_NEUTRAL, WR_SetFollowerState's other states give
        // GROUP_FRIENDLY, and joining the active party (0x00637560) gives the party's group, so
        // what is hostile to the hero (the Wilds' wolves, group 4) is hostile to him and his AI
        // finds enemies to fight.
        let group = crate::game::combat::perception::group;
        let mut w = World::default();
        let hero = w.hero();
        let alistair = newcomer(&mut w, "gen00fl_alistair");
        w.set_group_hostility(0, 4, 1);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(AVAILABLE)]);
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
        assert!(!w.hostile(group(&w, alistair), 4));
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
        assert_eq!(group(&w, alistair), 0);
        assert!(w.hostile(group(&w, alistair), 4));
        // Already a member: a script's SetGroupId stands through ACTIVE again (the join skips a
        // creature already in the party's lists).
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
        assert_eq!(group(&w, alistair), 5);
        // Out of the party again, the scripts' own group (FRIENDLY) is theirs to set.
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(UNAVAILABLE)]);
        assert_eq!(group(&w, alistair), 2);
    }

    /// The controlled creature's orientation vector in the test of 0x00666650.
    const LEADER_ORIENTATION: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    /// Whether `p` and `q` are within 1e-4 on every axis.
    fn near(p: Vec3, q: Vec3) -> bool {
        (p - q).to_array().iter().all(|d| d.abs() < 1e-4)
    }

    #[test]
    fn the_follower_would_be_location() {
        let (mut w, hero, area, a) = hero_and_follower_in_area();
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // The hero at the origin facing +y: a in slot 0, b in slot 1, behind and to each side.
        let spot = would_be_of(&mut w, a, hero, None).unwrap();
        assert!(near(spot, Vec3::new(-1.5, -1.0, 0.0)), "{spot:?}");
        let spot = would_be_of(&mut w, b, hero, None).unwrap();
        assert!(near(spot, Vec3::new(1.5, -1.0, 0.0)), "{spot:?}");
        // One in neither list: -1 (0x00631DE4), past the table; with no host to search, the leader's own place.
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        let spot = would_be_of(&mut w, stranger, hero, None).unwrap();
        assert!(near(spot, Vec3::new(0.0, 0.0, 0.0)), "{spot:?}");
        // The controlled creature itself: the exe answers false (0x00632640 `param_1 != param_2`).
        w.place_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(would_be_of(&mut w, hero, hero, None), None);
        // The host's free ground replaces the slot's spot (the cleanup of `SlotLocation`).
        let free = w.place(hero).unwrap().position;
        let ground = |_: Vec3, _: Vec3| Some(free);
        assert_eq!(would_be_of(&mut w, a, hero, Some(&ground)), Some(free));
    }

    /// `get_follower_would_be_location` with a host-less `Functions` over `w`.
    fn would_be_of(
        w: &mut World,
        o: u32,
        leader: u32,
        ground: Option<crate::game::party::follow::Ground>,
    ) -> Option<Vec3> {
        crate::game::party::follow::get_follower_would_be_location(
            &mut crate::scripting::delivery::functions(w).game,
            o,
            leader,
            ground,
        )
    }

    /// A hero in an area with one ACTIVE follower `a` in it, for the tests of 0x00666650.
    fn hero_and_follower_in_area() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.put_in_area(hero, area);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        (w, hero, area, a)
    }

    /// The location GetFollowerWouldBeLocation of `o` pushes, the hero running it.
    fn would_be_location(w: &mut World, o: u32) -> Location {
        let hero = w.hero();
        let got = call(w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(o)]);
        let Value::Engine(crate::scripting::value::Engine { data, .. }) = &got[0] else {
            panic!("{got:?}")
        };
        let Some(crate::world::state::engine_structures::EngineData::Location(l)) = data.as_deref() else {
            panic!("no location")
        };
        *l
    }

    /// GetFollowerWouldBeLocation (0x00666650): the position is the spot 0x00632640 -> 0x00760810 gives the follower's
    /// slot behind the controlled creature (MOVAPS at 0x0066671D): slot 0 behind the hero at the origin is to its left.
    /// It only reads: the follower stays where it is, the party and the controlled creature are as they were, and a
    /// second call answers the same location.
    #[test]
    fn get_follower_would_be_location_0x00666650_positions_at_the_slots_spot() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        let l = would_be_location(&mut w, a);
        assert_eq!(Some(l.position), would_be_of(&mut w, a, hero, None));
        assert!(near(l.position, Vec3::new(-1.5, -1.0, 0.0)), "{:?}", l.position);
        w.place_mut(a).unwrap().position = Vec3::new(7.0, 2.0, 0.0);
        let before = (members(&w), pool(&w), controlled(w.party_state()));
        assert_eq!(would_be_location(&mut w, a), l);
        assert_eq!(w.place(a).unwrap().position, Vec3::new(7.0, 2.0, 0.0));
        assert_eq!((members(&w), pool(&w), controlled(w.party_state())), before);
    }

    /// 0x00666650: the location holds the controlled creature's area (+0x254 at 0x00666714) and orientation vector
    /// (+0x130, MOVAPS at 0x00666725), not the follower's: a follower in another area and facing elsewhere is answered
    /// with the hero's.
    #[test]
    fn get_follower_would_be_location_0x00666650_takes_the_controlled_creatures_area_and_orientation() {
        let (mut w, hero, area, a) = hero_and_follower_in_area();
        w.place_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "", w.module(), Vec3::ZERO);
        w.put_in_area(a, elsewhere);
        w.place_mut(a).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        let l = would_be_location(&mut w, a);
        assert_eq!((l.area, l.orientation), (area, Some(LEADER_ORIENTATION)));
    }

    /// 0x00666650 for the controlled creature itself: 0x00632640 answers false (its `param_1 != param_2`, 0x00632652)
    /// and the default CScriptLocation (0x007ABD00) is pushed. For a creature in neither list its slot is past the
    /// table (0x00760819) and, with no host to search, the answer is the controlled creature's own place, in its area
    /// and with its orientation.
    #[test]
    fn get_follower_would_be_location_0x00666650_of_the_controlled_creature_and_past_the_table() {
        let (mut w, hero, area, _) = hero_and_follower_in_area();
        w.place_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        w.place_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        assert_eq!(would_be_location(&mut w, hero), Location::empty());
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::new(9.0, 9.0, 0.0));
        let l = would_be_location(&mut w, stranger);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(3.0, 4.0, 0.0), Some(LEADER_ORIENTATION))
        );
    }

    /// 0x00666650 pops one object (0x0066668E) and pushes one location (StackPushEngineStructure type 1, 0x00666739): a
    /// value beneath its argument stays, under the answer.
    #[test]
    fn get_follower_would_be_location_0x00666650_pops_one_object_and_pushes_one_location() {
        let (mut w, _, _, a) = hero_and_follower_in_area();
        let ran = run(&mut w, GET_FOLLOWER_WOULD_BE_LOCATION, 1, &[O(a), I(5)]);
        assert!(ran.ok(), "{:?}", ran.result);
        assert!(matches!(ran.stack[..], [I(5), Value::Engine(_)]), "{:?}", ran.stack);
    }

    /// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): the follower's slot is taken about the
    /// controlled creature, `CClientExoApp::GetControlledCreatureId` (0x00632BD6, pushed at 0x00632BE4), not the
    /// leader: controlling another member moves the answer to its formation.
    #[test]
    fn get_follower_formation_position_for_controlled_0x00632bb0_is_about_the_controlled_creature() {
        let (mut w, hero, area, a) = hero_and_follower_in_area();
        w.place_mut(a).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        let about_hero = would_be_of(&mut w, b, hero, None).unwrap();
        set_selection(&mut w, a, false);
        assert_eq!(controlled(w.party_state()), a);
        let l = would_be_location(&mut w, b);
        let about_a = would_be_of(&mut w, b, a, None).unwrap();
        assert_eq!((l.area, l.position), (area, about_a));
        assert_ne!(l.position, about_hero);
        // The controlled creature itself now answers false (0x00632640's `param_1 != param_2`), the hero does not.
        assert_eq!(would_be_location(&mut w, a), Location::empty());
        assert_ne!(would_be_location(&mut w, hero), Location::empty());
    }

    /// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): with nobody controlled the id passed is -1
    /// (`GetControlledCreatureId` 0x005D5CAE, `OR EAX,-1`), so there is no leader and the answer is the default
    /// location.
    #[test]
    fn get_follower_formation_position_for_controlled_0x00632bb0_with_nobody_controlled_has_no_leader() {
        let (mut w, _, _, a) = hero_and_follower_in_area();
        w.party_state_mut().selection.put(&[]);
        assert_eq!(controlled(w.party_state()), OBJECT_INVALID);
        assert_eq!(would_be_location(&mut w, a), Location::empty());
    }

    #[test]
    fn tactics_rules() {
        let mut w = World::default();
        let hero = w.hero();
        let f = newcomer(&mut w, "f");
        let stranger = newcomer(&mut w, "s");
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        // Party AI: on for a follower, false for one with no tactics.
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(stranger)]), [I(0)]);
        call(&mut w, hero, SET_NUM_TACTICS, &[O(f), I(3), I(0)]);
        // A row is in use only with a target, a condition and a command (written as the screen writes them: the
        // scripts' write needs the tables).
        for (row, values) in [("0", ["1", "2", "3"]), ("1", ["1", "0", "3"])] {
            for (field, value) in ["Target", "Condition", "Command"].into_iter().zip(values) {
                crate::ai::tactics::screen::set_attribute(&mut w, f, &["TacticsList", row, field], value);
            }
        }
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(2)]), [I(0)]);
        // Off: no tactics counted, the rows kept.
        PartyTactics::of_mut(&mut w, f).unwrap().set_party_ai(false);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
        PartyTactics::of_mut(&mut w, f).unwrap().set_party_ai(true);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(3)]);
        // #34: one outside the pool has no tactics: 0 rows, nothing kept.
        call(&mut w, hero, SET_NUM_TACTICS, &[O(stranger), I(5), I(0)]);
        call(&mut w, hero, ADD_TACTIC_PRESET_ID, &[O(stranger), I(1)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(stranger)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_TACTIC_COMMAND, &[O(stranger), I(1)]), [I(0)]);
        // Joining the pool, a new object: 4 rows, on; leaving it (INVALID), dropped; back, anew.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(stranger)]), [I(4)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(hero)]), [I(4)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(4)]);
        assert_eq!(call(&mut w, hero, GET_TACTIC_COMMAND, &[O(f), I(1)]), [I(0)]);
    }
}
