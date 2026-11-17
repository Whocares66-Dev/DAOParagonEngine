//! The party's `ScriptCommand` handlers, by number.

use crate::ai::ai_level::update_ai_level;
use crate::game::commands::Location;
use crate::game::party::approval::for_script_get_follower_approval;
use crate::game::party::approval::for_script_set_follower_approval_description;
use crate::game::party::approval::for_script_set_follower_approval_enabled;
use crate::game::party::approval::modify_follower_approval;
use crate::game::party::approval::queue_approval_notice;
use crate::game::party::follower_info::for_script_get_follow_party_leader;
use crate::game::party::follower_info::for_script_set_follow_party_leader;
use crate::game::party::follower_info::for_script_set_follower_locked;
use crate::game::party::follower_info::for_script_set_follower_sub_state;
use crate::game::party::follower_info::has_follower_entry;
use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::add_non_party_follower;
use crate::game::party::membership::for_script_set_party_leader;
use crate::game::party::membership::get_party;
use crate::game::party::membership::in_party;
use crate::game::party::membership::is_creature;
use crate::game::party::membership::pool;
use crate::game::party::party_ai::party_ai;
use crate::game::party::selection::controlled;
use crate::game::party::selection::for_script_set_controllable;
use crate::game::party::selection::set_selection;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::ADD_CREATURE_MONEY;
use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
use crate::scripting::commands::names::ADD_TO_PARTY;
use crate::scripting::commands::names::ADJUST_FOLLOWER_APPROVAL;
use crate::scripting::commands::names::END_HEARTBEAT;
use crate::scripting::commands::names::GET_AUTO_LEVEL_FOLLOWERS;
use crate::scripting::commands::names::GET_CREATURE_MONEY;
use crate::scripting::commands::names::GET_FOLLOW_PARTY_LEADER;
use crate::scripting::commands::names::GET_FOLLOWER_APPROVAL;
use crate::scripting::commands::names::GET_FOLLOWER_SUB_STATE;
use crate::scripting::commands::names::GET_FOLLOWER_WOULD_BE_LOCATION;
use crate::scripting::commands::names::GET_MAIN_CONTROLLED;
use crate::scripting::commands::names::INIT_HEARTBEAT;
use crate::scripting::commands::names::IS_FOLLOWER_LOCKED;
use crate::scripting::commands::names::IS_PARTY_AI_ENABLED;
use crate::scripting::commands::names::REMOVE_FROM_PARTY;
use crate::scripting::commands::names::REMOVE_NON_PARTY_FOLLOWER;
use crate::scripting::commands::names::SET_CONTROLLABLE;
use crate::scripting::commands::names::SET_CREATURE_MONEY;
use crate::scripting::commands::names::SET_FOLLOW_PARTY_LEADER;
use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_DESCRIPTION;
use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_ENABLED;
use crate::scripting::commands::names::SET_FOLLOWER_LOCKED;
use crate::scripting::commands::names::SET_FOLLOWER_STATE;
use crate::scripting::commands::names::SET_FOLLOWER_SUB_STATE;
use crate::scripting::commands::names::SET_PARTY_LEADER;
use crate::scripting::commands::names::SET_PRIMARY_CONTROLLED;
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;

impl Functions<'_> {
    fn state(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }

    pub(super) fn set_state(&mut self, o: u32, key: &'static str, v: i32) {
        if let Some(o) = self.world.get_mut(o) {
            o.state.insert(key, v);
        }
    }

    /// A party function by its number (one `handles` lists).
    pub(crate) fn party_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            // Money, a creature's alone, in copper: a member of the party pool's is the party's purse,
            // shared (the exe replaces its inventory with the party's when it joins the pool, its
            // money moved in: DAOLib dev/script_commands/inventory.md), kept on the party object;
            // SetFollowerState moves a joining creature's own money in. The notice (bNotify) is
            // the interface's.
            GET_CREATURE_MONEY => {
                // GetCreatureMoney (0x0066A980): 0 for anything not a creature.
                let o = m.pop_object()?;
                let v = if self.purse(o).is_some() {
                    self.world.money(o)
                } else {
                    0
                };
                m.push(Value::Int(v));
            }
            SET_CREATURE_MONEY => {
                // SetCreatureMoney (0x0066AA00 = SETGOLD): the total as given, no clamp (a negative one is
                // kept); nothing for anything not a creature. A member of the active party, bNotify set and the total
                // changed: `Notifications::AddMoney(new - old)` (0x0066AB16).
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                let notify = m.pop_int()? != 0;
                if self.purse(o).is_some() {
                    let old = self.world.money(o);
                    self.world.set_money(o, coppers);
                    if notify && coppers != old && in_party(self.world, o) {
                        let change = coppers.wrapping_sub(old);
                        self.world
                            .interface
                            .alert_requests
                            .push(crate::gui::AlertRequest::Money(change));
                    }
                }
            }
            // AddCreatureMoney 0x0066AB30: handler (DAOLib dev/script_commands)
            ADD_CREATURE_MONEY => {
                // AddCreatureMoney (0x0066AB30 = ADDGOLD): `Money::Add` (0x007C9FE0) adds the amount to the total with no
                // clamp (a debit may take the purse below 0). A member of the active party, bNotify set and the amount
                // not 0: `Notifications::AddMoney(amount)` (0x0066AC04).
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                let notify = m.pop_int()? != 0;
                if self.purse(o).is_some() {
                    self.world.purse_add(o, coppers);
                    if notify && coppers != 0 && in_party(self.world, o) {
                        self.world
                            .interface
                            .alert_requests
                            .push(crate::gui::AlertRequest::Money(coppers));
                    }
                }
            }

            // Control and leadership.
            // GetMainControlled 0x00660AE0: handler (DAOLib dev/script_commands)
            GET_MAIN_CONTROLLED => {
                // GetControlled (0x00660AE0): `GetControlledCreatureId` (0x005D5CA0 at 0x00660AF9) only where the client has a
                // party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00660AF1 and 0x00660AF7: `get_party`); with none,
                // the -1 set up front (`OR EAX,-1` at 0x00660AEC), OBJECT_INVALID.
                let o = if get_party(self.world).is_some() {
                    controlled(self.world)
                } else {
                    OBJECT_INVALID
                };
                m.push(Value::Object(o)); // CALL 0x00A2D980 at 0x00660B05
            }
            SET_PRIMARY_CONTROLLED => {
                // SetPrimaryControlled (0x00661050, DAOLib dev/script_commands/spells_combat.md):
                // SetControllable(TRUE) on it, then, if it is alive, CCParty::SetSelection(id, 0, 1)
                // (0x006368F0): the selection made it, so it is controlled (#34, party.rs's
                // `set_selection`: a party member only, AI levels given, queues kept, no
                // ON_SELECT). The leader is left (the switch only compares it, 0x00636B25: the
                // party-rules reading of #34). All of it only where the client has a party (`GetParty` 0x005D57C0 at
                // 0x00661074, the JZ at 0x0066107D: `get_party`); with none, nothing. The exe crashes on an invalid or
                // non-creature object (SetControllable's null `this`, 0x00661092); here nothing is done.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066105B
                if get_party(self.world).is_some() && is_creature(self.world, o) {
                    for_script_set_controllable(self.world, o, true); // CALL 0x006A5F40 at 0x00661096
                    // The controllable byte (+0x7F9, 0x0066109F) was just set; the dead test is slot 0x1D0 (0x006610B2).
                    if !self.world.creature_dead(o) {
                        set_selection(self.world, o, false); // SetPrimaryControlled's call, 0x006610C2
                    }
                }
            }
            // SetPartyLeader 0x00661320: handler (DAOLib dev/script_commands)
            SET_PARTY_LEADER => {
                // SetPartyLeader (0x00636180, Party.md): the leader is any creature found, in the
                // active party or not; who the player controls does not change. Its move to the
                // front of the active party's stored list is done here, once (`move_to_front`, 0x00636216). The talk
                // table's gender is set from it (0x006361D5, called at 0x0066135A: female when the creature's gender is
                // 2), which the host's tables follow. Only where the client has a party (`GetParty` 0x005D57C0 at 0x0066134B,
                // the JZ at 0x00661352: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00661333
                if get_party(self.world).is_some() {
                    for_script_set_party_leader(self.world, o); // CALL 0x00636180 at 0x0066135A
                }
            }
            // SetControllable 0x00660FF0: handler (DAOLib dev/script_commands)
            SET_CONTROLLABLE => {
                // SetControllable (0x006A5F40, spells_combat.md): the flag on a creature alone. Made
                // uncontrollable, it is deselected (Deselect 0x00639DB0, as a death's: a sole
                // selected one gives way to the next character, or stays); only if nobody is then
                // controlled is the first member of the active party (in its order) controllable
                // and alive made the selection (0x00636C00), or none (-1: lib-agent-2-sel-start.md).
                let o = m.pop_object()?;
                let controllable = m.pop_int()? != 0;
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                for_script_set_controllable(self.world, o, controllable);
            }
            // GetAutoLevelFollowers 0x00666300: handler (DAOLib dev/script_commands)
            GET_AUTO_LEVEL_FOLLOWERS => {
                // GetAutoLevelFollowers (0x00666300): the party's AutoLevelDefault (+0x84, getter 0x00838210), 0 or 1.
                m.push(Value::Int(i32::from(self.world.party_state.auto_level_default)));
            }

            // Followers.
            SET_FOLLOWER_STATE => {
                // SetFollowerState (0x0065E6E0): only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58,
                // the JZs at 0x0065E767 and 0x0065E776: `get_party`); with none, nothing. Before the set it sends online
                // telemetry ('GAME', with 'FJON' for a state not 0 on a creature outside the pool or 'FLEV' for 0 on one in
                // it) for a creature whose tag is not "player" (the `!=` 0x004C0E50 at 0x0065E890) and is a row of the
                // module's party picker table (column 0x88578372, 0x0065E8F9), the tag from its ninth character as the
                // text. `ForScript_SendOnlineTelemetry` (0x0047D4D0 at 0x0065E96A) returns at once with no online service
                // and changes no game state (gui/functions.rs), so it is not kept.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E732
                let state = m.pop_int()?; // CALL 0x00A2F3C0 at 0x0065E750
                if get_party(self.world).is_some() {
                    self.set_follower_state(o, state); // CALL 0x0063B9A0 at 0x0065E9B4
                }
            }
            // GetFollowerSubState 0x0065E9E0, IsFollowerLocked 0x0065EAD0: handler (DAOLib dev/script_commands)
            GET_FOLLOWER_SUB_STATE | IS_FOLLOWER_LOCKED => {
                // GetFollowerSubState, IsFollowerLocked (0x006328E0, 0x006329B0, Party.md): the
                // follower map's entry +4 and +8; 0 for a creature with no entry (not in the pool,
                // or not a creature at all). Both handlers ask only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EA18 and 0x0065EA1F, 0x0065EB08 and
                // 0x0065EB0F: `get_party`); with none, 0 is pushed (`XOR ESI,ESI` at 0x0065E9F5, 0x0065EAE5).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E9F7, 0x0065EAE7
                let key = if command == GET_FOLLOWER_SUB_STATE {
                    "follower_substate"
                } else {
                    "follower_locked"
                };
                let v = if get_party(self.world).is_some() && has_follower_entry(self.world, o) {
                    self.state(o, key, 0)
                } else {
                    0
                };
                m.push(Value::Int(v));
            }
            // SetFollowerSubState 0x0065EA50, SetFollowerLocked 0x0065EB40: handler (DAOLib dev/script_commands)
            SET_FOLLOWER_SUB_STATE | SET_FOLLOWER_LOCKED => {
                // SetFollowerSubState (any int, as given), SetFollowerLocked (non-zero is 1)
                // (0x00632880, 0x00632950, Party.md): written to the follower map's entry, with no
                // event; a creature with no entry is given none. A locked follower's state is not
                // to be changed by the player through the interface (its doc comment), which has
                // no party picker yet; scripts may still change it. Both handlers write only where the
                // client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EAA3 and
                // 0x0065EAAA, 0x0065EB93 and 0x0065EB9A: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EA6E, 0x0065EB5E
                let v = m.pop_int()?; // CALL 0x00A2F3C0 at 0x0065EA8C, 0x0065EB7C
                if get_party(self.world).is_none() {
                    return Ok(());
                }
                if command == SET_FOLLOWER_SUB_STATE {
                    for_script_set_follower_sub_state(self.world, o, v); // CALL 0x00632880 at 0x0065EAB5
                } else {
                    for_script_set_follower_locked(self.world, o, v != 0); // SETNZ 0x0065EBA4, CALL 0x00632950 at 0x0065EBA9
                }
            }
            // GetFollowPartyLeader 0x0065EBC0: handler (DAOLib dev/script_commands)
            GET_FOLLOW_PARTY_LEADER => {
                // GetFollowPartyLeader (0x00632A80, Party.md): the follower map's entry +9; TRUE
                // for a creature with no entry (the backend's default). #34: a new entry is made
                // with it 1 (0x0063A0D5, DAOLib dev/PARTY.md), whoever the creature is. The handler asks only where the client
                // has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EBF8 and 0x0065EBFF: `get_party`); with
                // none, 0 is pushed (`XOR ESI,ESI` at 0x0065EBD5), not the backend's TRUE.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EBD7
                let v = get_party(self.world).is_some() && for_script_get_follow_party_leader(self.world, o); // CALL 0x00632A80 at 0x0065EC06
                m.push(Value::Int(v.into())); // CALL 0x00A2D650 at 0x0065EC15
            }
            // SetFollowPartyLeader 0x0065EC30: handler (DAOLib dev/script_commands)
            SET_FOLLOW_PARTY_LEADER => {
                // SetFollowPartyLeader (0x00632A20, Party.md): non-zero is 1, written to the
                // follower map's entry, none given to a creature without one. Following itself is
                // the host's to play. The handler writes only where the client has a party (`g_clientExoApp`+0xD0 then its
                // +0x58, the JZs at 0x0065EC83 and 0x0065EC8A: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EC4E
                let follow = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0065EC6C, SETNZ 0x0065EC94
                if get_party(self.world).is_some() {
                    for_script_set_follow_party_leader(self.world, o, follow); // CALL 0x00632A20 at 0x0065EC99
                }
            }
            // GetFollowerApproval 0x00661190 (ForScript_GetFollowerApproval 0x006341C0: the approval record of that follower id in the party's list, its approval attribute; 0 for none)
            GET_FOLLOWER_APPROVAL => {
                // Asked only where the client has a party (`GetParty` 0x005D57C0 at 0x006611B3, the JZ at 0x006611BE:
                // `get_party`); with none, the 0 set at 0x006611BA is pushed.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066119B
                let v = if get_party(self.world).is_some() {
                    for_script_get_follower_approval(self.world, o) // CALL 0x006341C0 at 0x006611C4
                } else {
                    0
                };
                m.push(Value::Int(v)); // CALL 0x00A2D650 at 0x006611D0
            }
            // AdjustFollowerApproval 0x006610D0: handler (DAOLib dev/script_commands)
            ADJUST_FOLLOWER_APPROVAL => {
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
                if get_party(self.world).is_none() {
                    return Ok(());
                }
                modify_follower_approval(self.world, o, amount); // CALL 0x006311A0 at 0x00661142
                // IsInPartyPool (0x006316F0 at 0x0066115F): the pool list +0x244.
                if notify && amount != 0 && pool(self.world).contains(&o) {
                    queue_approval_notice(self.world, o, amount);
                }
            }
            // SetFollowerApprovalEnabled 0x006611F0: handler (DAOLib dev/script_commands)
            SET_FOLLOWER_APPROVAL_ENABLED => {
                // Enabled with no record makes one, approval 0 and no description; disabled with
                // one deletes it, its approval and description lost (0x00635960, Party.md). Only where the client has a
                // party (`GetParty` 0x005D57C0 at 0x0066122B, the JZ at 0x00661232: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006611FE
                let enabled = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0066121C, SETNZ 0x0066123C
                if get_party(self.world).is_some() {
                    for_script_set_follower_approval_enabled(self.world, o, enabled); // CALL 0x00635960 at 0x00661243
                }
            }
            // SetFollowerApprovalDescription 0x00661250 (ForScript_SetFollowerApprovalDescription 0x00631290: the record of that follower id gets the description; none, nothing)
            SET_FOLLOWER_APPROVAL_DESCRIPTION => {
                // Only where the client has a party (`GetParty` 0x005D57C0 at 0x006612BA, the JZ at 0x006612C3: `get_party`);
                // with none, nothing. The int is the LocString's string reference (0x004D1C70 at 0x006612CE).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066127F
                let strref = m.pop_int()?; // CALL 0x00A2F3C0 at 0x006612AB
                if get_party(self.world).is_some() {
                    for_script_set_follower_approval_description(self.world, o, strref as u32); // CALL 0x00631290 at 0x006612E7
                }
            }
            // AddNonPartyFollower 0x00661370: handler (DAOLib dev/script_commands)
            ADD_NON_PARTY_FOLLOWER => {
                // AddNonPartyFollower (0x006342E0, called at 0x006613B0 only where the client has a party: `GetParty` 0x005D57C0
                // at 0x006613A0, the JZ at 0x006613A7, `get_party`; with none, the 0 set at 0x00661385 is pushed and nothing
                // changes), Party.md): a creature in neither the list nor
                // the party pool is added, UpdateAILevel run on it (0x00634347), its LOD class +0x240 made 0 (the party's,
                // read where the band pass lists its candidates: a member of the list is class 0) and it is made active
                // if IsActive says it is not (0x0063436E); TRUE. Else FALSE. The party's slot +0x64 is a no-op.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00661387
                // The LOD class +0x240 = 0 (`MOV [ESI+0x240],0` at 0x00634352) is the list's membership: the band pass reads a
                // member of it as class 0 (performer.rs), so there is no field to write.
                let added = get_party(self.world).is_some() && add_non_party_follower(self.world, o); // CALL 0x006342E0 at 0x006613B0
                m.push(Value::Int(added.into())); // CALL 0x00A2D650 at 0x006613BE
            }
            // RemoveNonPartyFollower 0x006613E0: handler (DAOLib dev/script_commands)
            REMOVE_NON_PARTY_FOLLOWER => {
                // RemoveNonPartyFollower (0x00631E00): only an id in the list does anything (0x00631E19): it leaves the list and
                // the creature, where there is one, has UpdateAILevel run on it (0x00631E60: slot 0x154), so its level is
                // chosen without the list's membership. It is not made inactive. Its LOD class +0x240 returning to 1 is the
                // list's membership again (the band pass reads it so); the exe also clears the bool at +0xB70 and the
                // model's unavailable levels (0x00631E79), and releases the party area slot, which move_marker.rs's
                // per-update pass does. All of it only where the client has a party (`GetParty` 0x005D57C0 at 0x0066140B, the
                // JZ at 0x00661412: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006613F3
                if get_party(self.world).is_none() {
                    return Ok(());
                }
                // CALL 0x00631E00 at 0x0066141A
                let list = &mut self.world.party_state.non_party;
                if let Some(at) = list.iter().position(|&f| f == o) {
                    list.remove(at);
                    if let Some(c) = self.world.get_mut(o) {
                        c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT; // 0x00631E80
                        c.unavailable_levels = 0; // SetUnavailableLevels(0), 0x00631E79
                    }
                    update_ai_level(self.world, o); // slot 0x154, 0x00631E60
                }
            }
            ADD_TO_PARTY => {
                // AddToParty (oCreatureToAdd, oPlayer), registered by the exe and commented out of
                // script.ldf; its second object is popped and never used. SetFollowerState(o,
                // ACTIVE) (0x0065E560, DAOLib dev/PARTY.md), only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5A3 and 0x0065E5AA:
                // `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E56D
                m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E58C
                if get_party(self.world).is_some() {
                    self.set_follower_state(o, ACTIVE); // CALL 0x0063B9A0 at 0x0065E5B2
                }
            }
            REMOVE_FROM_PARTY => {
                // RemoveFromParty (oCreature): SetFollowerState(oCreature, INVALID) (0x0065E5C0 to
                // 0x0063B9A0, 0x0065E5FF checked by lib-agent-2), only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5F3 and 0x0065E5FA:
                // `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E5D3
                if get_party(self.world).is_some() {
                    self.set_follower_state(o, 0); // CALL 0x0063B9A0 at 0x0065E602
                }
            }
            // GetFollowerWouldBeLocation 0x00666650: handler (DAOLib dev/script_commands)
            GET_FOLLOWER_WOULD_BE_LOCATION => {
                // #34: GetFollowerWouldBeLocation (0x00632640 to 0x00760810(..., arrival 0), DAOLib
                // dev/PARTY.md): its slot of the walking formation about the controlled creature
                // (follow.rs's `get_follower_would_be_location`), on free ground by the host's walk grid
                // (`Data::free_formation_spot`: the cleanup the exe's `SlotLocation` makes, CALL 0x00632BB0 at 0x006666D5).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066668E
                let leader = controlled(self.world);
                let data = self.data;
                // The free-cell cleanup is `SlotLocation`'s `NearestFree` (CALL 0x0073E7F0 at 0x00760703, in `WouldBeLocation`).
                let ground = |spot: Vec3, toward: Vec3| data?.free_formation_spot(spot, toward); // CALL 0x0073E7F0 at 0x00760703
                // CALL 0x00632640 at 0x00632BCD, which calls `PartyFollow::WouldBeLocation` (CALL 0x00760810 at 0x00632691).
                let spot = crate::game::party::follow::get_follower_would_be_location(self, o, leader, Some(&ground)); // CALL 0x00632BB0 at 0x006666D5, 0x00632640 at 0x00632BCD, 0x00760810 at 0x00632691, 0x0073E370 at 0x0076092B
                // The location is the controlled creature's area and orientation vector (+0x254, +0x130: `MOVAPS` at 0x00666725,
                // 0x0066672C) at the spot; where the exe answered false, the default `CScriptLocation` (0x007ABD00, 0x006666F6).
                let l = match (self.world.get(leader), spot) {
                    (Some(l), Some(spot)) => Location {
                        area: l.area,
                        position: spot,
                        ..Location::default()
                    }
                    .with_vector(l.orientation),
                    _ => Location::empty(), // CALL 0x007ABD00 at 0x006666F6
                };
                let v = self.keep_location(l);
                m.push(v);
            }
            IS_PARTY_AI_ENABLED => {
                // #34: IsPartyAIEnabled (0x0066AC60): the follower's tactics' Enabled, on unless
                // switched off (party_ai); false for a creature with no tactics (not a follower).
                let o = m.pop_object()?;
                m.push(Value::Int(party_ai(self.world, o).into()));
            }

            // The heartbeat: kept on the creature; the host raises its events.
            // InitHeartbeat 0x00666380: handler (DAOLib dev/script_commands)
            INIT_HEARTBEAT => {
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00666395
                let interval = m.pop_float()?; // CALL 0x00A2F410 at 0x006663CC
                // `GetCreatureById` (0x005D58C0 at 0x006663B4): a creature alone; anything else, nothing (the JZ at 0x006663E3).
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                if let Some(o) = self.world.get_mut(o) {
                    // ForScript_InitHeartbeat (0x0069F440): the interval (+0xC98) and the accumulator (+0xC9C) = 0.
                    o.creature.heartbeat = Some(interval);
                    o.creature.timers.heartbeat_s = 0.0;
                }
            }
            // EndHeartbeat 0x00666400: handler (DAOLib dev/script_commands)
            END_HEARTBEAT => {
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00666413
                // `GetCreatureById` (0x005D58C0 at 0x0066642F): a creature alone; anything else, nothing (the JZ at 0x00666436).
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                // ForScript_EndHeartbeat (0x0069F460): the interval (+0xC98) and the sum (+0xC9C) both 0.0; an interval of 0
                // never beats (the update's `> 0` test), which `None` is.
                if let Some(o) = self.world.get_mut(o) {
                    o.creature.heartbeat = None;
                    o.creature.timers.heartbeat_s = 0.0;
                }
            }
            _ => unreachable!("handles() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the party functions take (script.ldf).
pub(crate) fn handles(command: u16) -> bool {
    match command {
        GET_MAIN_CONTROLLED | GET_AUTO_LEVEL_FOLLOWERS => true, // GetMainControlled, GetAutoLevelFollowers
        IS_FOLLOWER_LOCKED | GET_FOLLOW_PARTY_LEADER => true,   // IsFollowerLocked, GetFollowPartyLeader
        // SetFollowerSubState, SetFollowerLocked, SetFollowPartyLeader, SetControllable
        SET_FOLLOWER_SUB_STATE | SET_FOLLOWER_LOCKED | SET_FOLLOW_PARTY_LEADER | SET_CONTROLLABLE => true,
        // GetCreatureMoney, SetPrimaryControlled, SetPartyLeader, GetFollowerSubState,
        // GetFollowerApproval, AddNonPartyFollower, RemoveNonPartyFollower,
        // GetFollowerWouldBeLocation, IsPartyAIEnabled, EndHeartbeat
        GET_CREATURE_MONEY
        | SET_PRIMARY_CONTROLLED
        | SET_PARTY_LEADER
        | GET_FOLLOWER_SUB_STATE
        | GET_FOLLOWER_APPROVAL
        | ADD_NON_PARTY_FOLLOWER
        | REMOVE_NON_PARTY_FOLLOWER
        | GET_FOLLOWER_WOULD_BE_LOCATION
        | IS_PARTY_AI_ENABLED
        | END_HEARTBEAT => true,
        REMOVE_FROM_PARTY => true, // RemoveFromParty, not in script.ldf (the exe's registration)
        ADD_TO_PARTY => true,      // AddToParty, not in script.ldf (the exe's registration)
        // SetFollowerState, SetFollowerApprovalEnabled, SetFollowerApprovalDescription,
        // InitHeartbeat
        SET_FOLLOWER_STATE | SET_FOLLOWER_APPROVAL_ENABLED | SET_FOLLOWER_APPROVAL_DESCRIPTION | INIT_HEARTBEAT => true,
        ADD_CREATURE_MONEY | SET_CREATURE_MONEY | ADJUST_FOLLOWER_APPROVAL => true, // AddCreatureMoney, SetCreatureMoney, AdjustFollowerApproval
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::game::party::approval::APPROVAL;
    use crate::game::party::approval::approval_records;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::LOCKED_ACTIVE;
    use crate::game::party::membership::SUSPENDED;
    use crate::game::party::membership::UNAVAILABLE;
    use crate::game::party::membership::follower_state;
    use crate::game::party::membership::in_pool;
    use crate::game::party::membership::is_non_party_follower;
    use crate::game::party::membership::leader;
    use crate::game::party::membership::members;
    use crate::game::party::membership::members_in_order;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::party_ai::set_party_ai;
    use crate::game::party::selection::selection;
    use crate::game::party::tests_support::approval_of;
    use crate::game::party::tests_support::approving;
    use crate::game::party::tests_support::hero_and_follower;
    use crate::game::party::tests_support::non_party_followers;
    use crate::game::party::tests_support::tagged_follower;
    use crate::gui::interface_queues::take_alert_requests;
    use crate::gui::interface_queues::take_approval_notices;
    use crate::scripting::commands::names::ADD_TACTIC_PRESET_ID;
    use crate::scripting::commands::names::GET_FOLLOWER_STATE;
    use crate::scripting::commands::names::GET_NUM_TACTICS;
    use crate::scripting::commands::names::GET_PARTY_LEADER;
    use crate::scripting::commands::names::GET_PARTY_LIST;
    use crate::scripting::commands::names::GET_PARTY_POOL_LIST;
    use crate::scripting::commands::names::GET_PARTY_SIZE;
    use crate::scripting::commands::names::GET_TACTIC_COMMAND;
    use crate::scripting::commands::names::IS_CONTROLLED;
    use crate::scripting::commands::names::IS_FOLLOWER;
    use crate::scripting::commands::names::IS_TACTIC_ENABLED;
    use crate::scripting::commands::names::SET_GROUP_ID;
    use crate::scripting::commands::names::SET_NUM_TACTICS;
    use crate::scripting::commands::names::SET_TACTIC_ENTRY;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Runs SetPartyLeader on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_party_leader_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            SET_PARTY_LEADER,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x00661333: one object is popped and nothing pushed; the cell beneath stays.
    #[test]
    fn set_party_leader_0x00661320_pops_one_object_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let (r, stack) = set_party_leader_on(&mut w, &[I(7), O(a)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7)]);
        assert_eq!(leader(&w), a);
        assert_eq!(members_in_order(&w), [a, hero]);
    }

    /// 0x0066133C: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; the leader stays.
    #[test]
    fn set_party_leader_0x00661320_a_failed_pop_is_an_error_and_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let (r, _) = set_party_leader_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_party_leader_on(&mut w, &[I(a as i32)]);
        assert!(r.is_err());
        assert_eq!(leader(&w), hero);
        assert_eq!(members_in_order(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, None);
    }

    /// 0x0066134B-0x00661352: with no party ForScript_SetPartyLeader is not called: leader, order and talk gender stay.
    #[test]
    fn set_party_leader_0x00661320_does_nothing_with_no_party() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        w.get_mut(a).unwrap().state.insert("gender", GENDER_FEMALE);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = set_party_leader_on(&mut w, &[O(a)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(leader(&w), hero);
        assert_eq!(members_in_order(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, None);
    }

    /// 0x0066135A to 0x00636180: a creature outside the active party is made the leader too; the active list is not
    /// changed for it (VectorContains finds it not).
    #[test]
    fn set_party_leader_0x00661320_makes_a_creature_outside_the_party_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(outside)]);
        assert_eq!(leader(&w), outside);
        assert_eq!(members_in_order(&w), [hero, a]);
    }

    /// The talk gender follows each new leader: female for GENDER_FEMALE, else male.
    #[test]
    fn set_party_leader_0x00661320_sets_the_talk_gender_from_the_leader() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        w.get_mut(a).unwrap().state.insert("gender", GENDER_FEMALE);
        w.get_mut(b).unwrap().state.insert("gender", 1);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(a)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// JZ at 0x00636199 through the command: a placeable, OBJECT_INVALID or an id of nothing changes no leader, order or
    /// talk gender, and the command answers 0.
    #[test]
    fn set_party_leader_0x00661320_ignores_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            let (r, _) = set_party_leader_on(&mut w, &[O(o)]);
            assert_eq!(r, Ok(()), "{o}");
            assert_eq!(leader(&w), hero, "{o}");
            assert_eq!(members_in_order(&w), [hero, a], "{o}");
            assert_eq!(w.party_state.talk_female, None, "{o}");
        }
    }

    /// Runs GetAutoLevelFollowers on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn auto_level_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            GET_AUTO_LEVEL_FOLLOWERS,
            0,
        );
        (r, m.stack().to_vec())
    }

    /// 0x00666322: nothing is popped; one int is pushed over what the stack holds.
    #[test]
    fn get_auto_level_followers_0x00666300_pops_nothing_and_pushes_one_int() {
        let mut w = World::default();
        let (r, stack) = auto_level_on(&mut w, &[I(7), I(8)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7), I(8), I(0)]);
    }

    /// 0x00666313, 0x0066631E: the party's AutoLevelDefault byte (+0x84), zero-extended: 1 set, 0 clear.
    #[test]
    fn get_auto_level_followers_0x00666300_pushes_the_auto_level_default() {
        let mut w = World::default();
        w.party_state.auto_level_default = false;
        assert_eq!(auto_level_on(&mut w, &[]).1, [I(0)]);
        w.party_state.auto_level_default = true;
        assert_eq!(auto_level_on(&mut w, &[]).1, [I(1)]);
    }

    /// Each call reads the byte then: a change between calls is answered by the next, and a call changes nothing.
    #[test]
    fn get_auto_level_followers_0x00666300_follows_each_change() {
        let mut w = World::default();
        let hero = w.hero();
        for on in [true, false, true] {
            w.party_state.auto_level_default = on;
            assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(on.into())]);
            assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(on.into())]);
            assert_eq!(w.party_state.auto_level_default, on);
        }
    }

    /// GetFollowerState (0x0065E670) with a party pushes the state 0x00632810 answers (CALL at 0x0065E6B6, pushed at
    /// 0x0065E6C4): a follower's state as stored, whichever it is.
    #[test]
    fn get_follower_state_0x0065e670_pushes_a_followers_stored_state() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(ACTIVE)]);
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(state)]);
        }
    }

    /// 0x0065E670 with a party: the hero never given a state pushes ACTIVE (its making's entry); a state a script
    /// sets on the hero is what is pushed after.
    #[test]
    fn get_follower_state_0x0065e670_pushes_the_heros_active_then_what_is_set() {
        let (mut w, hero, _) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(ACTIVE)]);
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(UNAVAILABLE)]);
    }

    /// 0x0065E670 with a party: OBJECT_INVALID, an id that is no object, a creature never given a state and a
    /// follower whose entry INVALID erased each push 0 (FOLLOWER_STATE_INVALID).
    #[test]
    fn get_follower_state_0x0065e670_pushes_0_for_an_id_with_no_entry() {
        let (mut w, hero, f) = hero_and_follower();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, 0);
        for o in [OBJECT_INVALID, 9999, stranger, f] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0065E670 with no party (`g_clientExoApp`+0xD0's +0x58 null, the JZ at 0x0065E6AF): 0x00632810 is not asked and
    /// the 0 in ESI (0x0065E685) is pushed, for the hero and a follower with a stored state alike.
    #[test]
    fn get_follower_state_0x0065e670_pushes_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        for o in [hero, f, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0065E670 pops one object (0x0065E687) and pushes one int (0x0065E6C4): a value beneath its argument is left
    /// where it was, under the answer, with a party and without.
    #[test]
    fn get_follower_state_0x0065e670_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_FOLLOWER_STATE,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(AVAILABLE)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// IsFollower (0x00660CF0) with a party pushes IsInParty's answer (0x00631830 at 0x00660D2E): 1 for a follower
    /// set ACTIVE or LOCKED_ACTIVE.
    #[test]
    fn is_follower_0x00660cf0_pushes_1_for_an_active_member() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
    }

    /// 0x00660CF0: the hero, never given a state, is ACTIVE from its making and so in the party.
    #[test]
    fn is_follower_0x00660cf0_pushes_1_for_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(hero)]), [I(1)]);
    }

    /// 0x00660CF0: a creature outside the active party (never given a state, INVALID, AVAILABLE, UNAVAILABLE,
    /// SUSPENDED) pushes 0.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_a_creature_not_in_the_party() {
        let (mut w, hero, f) = hero_and_follower();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(stranger)]), [I(0)]);
        for state in [0, AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)], "{state}");
        }
    }

    /// 0x00660CF0: a non-party follower (party +0x260) set ACTIVE is not on the active list IsInParty searches
    /// (+0x234), so 0 is pushed.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_a_non_party_follower() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "npf", "", w.module(), Vec3::ZERO);
        assert!(add_non_party_follower(&mut w, f));
        set_follower_state(&mut w, f, ACTIVE);
        assert!(is_non_party_follower(&w, f));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)]);
    }

    /// 0x00660CF0 with no client party (`g_clientExoApp`+0xD0's +0x58 null, the JZs at 0x00660D20 and 0x00660D27):
    /// IsInParty is not asked and the 0 in ESI (0x00660CFD) is pushed, for the hero and an active follower alike.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        for o in [hero, f] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(o)]), [I(0)]);
        }
    }

    /// 0x00660CF0: OBJECT_INVALID and an id that is no object push 0.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_no_object() {
        let (mut w, hero, _) = hero_and_follower();
        for o in [OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(o)]), [I(0)]);
        }
    }

    /// 0x00660CF0 pops one object (0x00660CFF) and pushes one int (0x00660D3C): the cell beneath is left under the
    /// answer, with a party and without.
    #[test]
    fn is_follower_0x00660cf0_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(1)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// GetFollowerSubState's handler (0x0065E9E0) with no client party (the JZs at 0x0065EA18 and 0x0065EA1F skip
    /// 0x006328E0): the 0 set up front (`XOR ESI,ESI` at 0x0065E9F5) is pushed, though the pool member's sub-state was set.
    #[test]
    fn get_follower_sub_state_0x0065e9e0_answers_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(3)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// 0x0065E9E0 only reads: asked twice it answers the same, and the entry, the follower state and the pool stay.
    #[test]
    fn get_follower_sub_state_0x0065e9e0_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(-7)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(-7)]);
        }
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// SetFollowerSubState's handler (0x0065EA50) with no client party (the JZs at 0x0065EAA3 and 0x0065EAAA skip
    /// 0x00632880): nothing is written, the pool member's entry keeps its sub-state.
    #[test]
    fn set_follower_sub_state_0x0065ea50_writes_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(9)]);
        assert_eq!(w.get(f).unwrap().state.get("follower_substate").copied(), Some(3));
    }

    /// 0x0065EA50 with a client party hands the object popped first (0x0065EA6E) and the int popped second (0x0065EA8C)
    /// to 0x00632880 (the CALL at 0x0065EAB5): the pool member's sub-state is the int as given, negative or large, the
    /// last one set.
    #[test]
    fn set_follower_sub_state_0x0065ea50_sets_the_int_as_given_with_a_party() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(get_party(&w).is_some());
        for v in [7, -4, i32::MAX, 0] {
            call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(v)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(v)]);
        }
        // Only the creature named is written: the hero's entry keeps its 0.
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(0)]);
    }

    /// 0x0065EA50 on a creature outside the pool: 0x00632880 finds no entry and makes none (0x006328C3), so nothing is
    /// kept for it and it is not brought into the pool.
    #[test]
    fn set_follower_sub_state_0x0065ea50_gives_a_creature_outside_the_pool_no_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(6)]).is_empty());
        assert_eq!(w.get(f).unwrap().state.get("follower_substate"), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// 0x0065EA50 pushes nothing (`XOR EAX,EAX` at 0x0065EABA), with a party and without one, and leaves the follower
    /// state and the pool as they were.
    #[test]
    fn set_follower_sub_state_0x0065ea50_pushes_no_value_and_keeps_the_state() {
        let (mut w, hero, f) = hero_and_follower();
        let before = (pool(&w), members(&w), follower_state(&w, f));
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(4)]).is_empty());
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        let party = w.party();
        w.destroy(party);
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]).is_empty());
    }

    /// IsFollowerLocked's handler (0x0065EAD0) with no client party (the JZs at 0x0065EB08 and 0x0065EB0F skip
    /// 0x006329B0): the 0 set up front (`XOR ESI,ESI` at 0x0065EAE5) is pushed, though the pool member is locked.
    #[test]
    fn is_follower_locked_0x0065ead0_answers_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(hero)]), [I(0)]);
    }

    /// 0x0065EAD0 pops one object (StackPopObject at 0x0065EAE7); with none on top, or a cell that is no object, the
    /// command fails the script (-0x27F, `MOV EAX,0xFFFFFD81` at 0x0065EAF0) and pushes nothing.
    #[test]
    fn is_follower_locked_0x0065ead0_fails_the_script_without_an_object() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        for cells in [vec![], vec![I(f as i32)], vec![Value::Float(1.0)]] {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER_LOCKED,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{cells:?}");
        }
        // The lock is still there, untouched by the failed calls.
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
    }

    /// 0x0065EAD0 pops its object alone and pushes the one int over the cell beneath it (StackPushInteger at 0x0065EB25).
    #[test]
    fn is_follower_locked_0x0065ead0_pops_the_object_alone() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        let ops = vec![
            crate::scripting::machine::Op::Const(I(5)),
            crate::scripting::machine::Op::Const(O(f)),
            crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER_LOCKED,
                args: 1,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(5), I(1)]);
    }

    /// SetFollowerLocked's handler (0x0065EB40) over the cells given (the first is the top): its result and the stack left.
    fn set_follower_locked(
        w: &mut World,
        hero: u32,
        cells: &[Value],
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .rev()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: SET_FOLLOWER_LOCKED,
            args: 2,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut Functions::new(w));
        (result, machine.stack().to_vec())
    }

    /// 0x0065EB40 pops the object (0x0065EB5E), then the int (0x0065EB7C); either failing fails the script (-0x27F at
    /// 0x0065EB67) and nothing is written: no object on top, an int where the object goes, or no int beneath it.
    #[test]
    fn set_follower_locked_0x0065eb40_fails_the_script_without_its_arguments() {
        let (mut w, hero, f) = hero_and_follower();
        for cells in [
            vec![],
            vec![I(f as i32), I(1)],
            vec![O(f)],
            vec![O(f), Value::Float(1.0)],
            vec![I(1), O(f)],
        ] {
            assert!(set_follower_locked(&mut w, hero, &cells).0.is_err(), "{cells:?}");
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)], "{cells:?}");
        }
    }

    /// 0x0065EB40 with no client party (the JZs at 0x0065EB93 and 0x0065EB9A skip 0x00632950): nothing is written, the
    /// pool member keeps its locked byte, set or clear.
    #[test]
    fn set_follower_locked_0x0065eb40_writes_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(0)]);
        assert_eq!(w.get(f).unwrap().state.get("follower_locked").copied(), Some(1));
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(hero), I(1)]);
        assert_ne!(w.get(hero).unwrap().state.get("follower_locked").copied(), Some(1));
    }

    /// 0x0065EB40 answers 0 (`XOR EAX,EAX` at 0x0065EBAE) and pushes nothing, with a party and without one: its two
    /// arguments are popped and the cell beneath them stays.
    #[test]
    fn set_follower_locked_0x0065eb40_pops_its_two_arguments_and_pushes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = set_follower_locked(&mut w, hero, &[O(f), I(1), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = set_follower_locked(&mut w, hero, &[O(f), I(0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// GetFollowPartyLeader's handler (0x0065EBC0) with no client party (the JZs at 0x0065EBF8 and 0x0065EBFF skip
    /// 0x00632A80): the 0 set up front (`XOR ESI,ESI` at 0x0065EBD5) is pushed, not the backend's TRUE, for a following pool
    /// member and for a creature with no entry alike. The backend itself still answers as before (the follow's update reads
    /// it with no such check).
    #[test]
    fn get_follow_party_leader_0x0065ebc0_answers_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for o in [f, hero, outside, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)], "{o}");
        }
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert!(for_script_get_follow_party_leader(&w, outside));
    }

    /// 0x0065EBC0 pops one object (StackPopObject at 0x0065EBD7); with none on top, or a cell that is no object, the command
    /// fails the script (-0x27F, `MOV EAX,0xFFFFFD81` at 0x0065EBE0) and pushes nothing.
    #[test]
    fn get_follow_party_leader_0x0065ebc0_fails_the_script_without_an_object() {
        let (mut w, hero, f) = hero_and_follower();
        for cells in [vec![], vec![I(f as i32)], vec![Value::Float(1.0)]] {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_FOLLOW_PARTY_LEADER,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{cells:?}");
        }
    }

    /// 0x0065EBC0 pops its object alone and pushes one int, 0 or 1 (`MOVZX ESI,AL` at 0x0065EC0B, StackPushInteger at
    /// 0x0065EC15), over the cell beneath it.
    #[test]
    fn get_follow_party_leader_0x0065ebc0_pops_the_object_alone() {
        let (mut w, hero, f) = hero_and_follower();
        for (follow, answer) in [(false, 0), (true, 1)] {
            for_script_set_follow_party_leader(&mut w, f, follow);
            let ops = vec![
                crate::scripting::machine::Op::Const(I(5)),
                crate::scripting::machine::Op::Const(O(f)),
                crate::scripting::machine::Op::Action {
                    command: GET_FOLLOW_PARTY_LEADER,
                    args: 1,
                },
                crate::scripting::machine::Op::Retn,
            ];
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            machine.run(&script, &mut Functions::new(&mut w)).unwrap();
            assert_eq!(machine.stack(), [I(5), I(answer)]);
        }
    }

    /// SetFollowPartyLeader's handler (0x0065EC30) over the cells given (the first is the top): its result and the stack
    /// left.
    fn set_follow_party_leader(
        w: &mut World,
        hero: u32,
        cells: &[Value],
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .rev()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: SET_FOLLOW_PARTY_LEADER,
            args: 2,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut Functions::new(w));
        (result, machine.stack().to_vec())
    }

    /// 0x0065EC30 pops the object (0x0065EC4E), then the int (0x0065EC6C); either failing fails the script (-0x27F at
    /// 0x0065EC57) and nothing is written: no object on top, an int where the object goes, or no int beneath it.
    #[test]
    fn set_follow_party_leader_0x0065ec30_fails_the_script_without_its_arguments() {
        let (mut w, hero, f) = hero_and_follower();
        for cells in [
            vec![],
            vec![I(f as i32), I(0)],
            vec![O(f)],
            vec![O(f), Value::Float(0.0)],
            vec![I(0), O(f)],
        ] {
            assert!(set_follow_party_leader(&mut w, hero, &cells).0.is_err(), "{cells:?}");
            assert_eq!(
                call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]),
                [I(1)],
                "{cells:?}"
            );
        }
    }

    /// 0x0065EC30 with no client party (the JZs at 0x0065EC83 and 0x0065EC8A skip 0x00632A20): nothing is written, the
    /// pool member keeps its follow byte, cleared or set.
    #[test]
    fn set_follow_party_leader_0x0065ec30_writes_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(1)]);
        assert_eq!(w.get(f).unwrap().state.get("follow_party_leader").copied(), Some(0));
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(hero), I(0)]);
        assert_ne!(w.get(hero).unwrap().state.get("follow_party_leader").copied(), Some(0));
    }

    /// GetControlled (0x00660AE0) with a client party: the controlled creature (GetControlledCreatureId 0x005D5CA0 at
    /// 0x00660AF9), the selection's first, the one selected last.
    #[test]
    fn get_controlled_0x00660ae0_answers_the_controlled_creature() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        set_selection(&mut w, f, false);
        assert_eq!(controlled(&w), f);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        set_selection(&mut w, hero, false);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
    }

    /// 0x00660AE0 with a client party and nobody selected: the party's -1, OBJECT_INVALID.
    #[test]
    fn get_controlled_0x00660ae0_answers_invalid_with_none_controlled() {
        let (mut w, hero, _) = hero_and_follower();
        w.party_state.selection.clear();
        assert!(get_party(&w).is_some());
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    /// 0x00660AE0 with no client party (the JZs at 0x00660AF1 and 0x00660AF7 skip 0x005D5CA0): the -1 set up front
    /// (`OR EAX,-1` at 0x00660AEC), OBJECT_INVALID, though a creature is still selected.
    #[test]
    fn get_controlled_0x00660ae0_answers_invalid_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_selection(&mut w, f, false);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(selection(&w), [f]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    /// 0x00660AE0 pops nothing and pushes one object (StackPushObject at 0x00660B05) over the cells beneath.
    #[test]
    fn get_controlled_0x00660ae0_pops_nothing_and_pushes_one_object() {
        let (mut w, hero, _) = hero_and_follower();
        let ops = vec![
            crate::scripting::machine::Op::Const(I(5)),
            crate::scripting::machine::Op::Const(I(6)),
            crate::scripting::machine::Op::Action {
                command: GET_MAIN_CONTROLLED,
                args: 0,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(5), I(6), O(hero)]);
    }

    /// 0x00660AE0 only reads: asked twice it answers the same, and the selection, the leader and the active party stay.
    #[test]
    fn get_controlled_0x00660ae0_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        set_selection(&mut w, f, false);
        let before = (selection(&w), leader(&w), members(&w));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        }
        assert_eq!((selection(&w), leader(&w), members(&w)), before);
    }

    /// 0x0065EC30 answers 0 (`XOR EAX,EAX` at 0x0065EC9E) and pushes nothing, with a party and without one: its two
    /// arguments are popped and the cell beneath them stays.
    #[test]
    fn set_follow_party_leader_0x0065ec30_pops_its_two_arguments_and_pushes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = set_follow_party_leader(&mut w, hero, &[O(f), I(0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = set_follow_party_leader(&mut w, hero, &[O(f), I(1), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// Runs RemoveNonPartyFollower on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn remove_non_party_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            REMOVE_NON_PARTY_FOLLOWER,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x006613F3: one object popped, nothing pushed; the cell beneath stays.
    #[test]
    fn remove_non_party_follower_0x006613e0_pops_one_object_and_leaves_the_cell_beneath() {
        let (mut w, _, dogs) = non_party_followers(1);
        let (r, stack) = remove_non_party_on(&mut w, &[I(7), O(dogs[0])]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7)]);
        assert!(w.party_state.non_party.is_empty());
    }

    /// 0x006613FC: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; the list stays.
    #[test]
    fn remove_non_party_follower_0x006613e0_a_failed_pop_is_an_error_and_removes_nothing() {
        let (mut w, _, dogs) = non_party_followers(1);
        let (r, _) = remove_non_party_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = remove_non_party_on(&mut w, &[I(dogs[0] as i32)]);
        assert!(r.is_err());
        assert_eq!(w.party_state.non_party, dogs);
    }

    /// 0x0066140B-0x00661412: with no party ForScript_RemoveNonPartyFollower is not called: the follower stays listed, its
    /// LOD class and unavailable levels kept; the command answers 0.
    #[test]
    fn remove_non_party_follower_0x006613e0_removes_nothing_with_no_party() {
        let (mut w, _, dogs) = non_party_followers(1);
        let dog = dogs[0];
        w.get_mut(dog).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = remove_non_party_on(&mut w, &[O(dog)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(w.party_state.non_party, [dog]);
        let c = w.get(dog).unwrap();
        assert_eq!(c.lod_class, crate::rendering::model_lod_level::LOD_CLASS_PARTY);
        assert_eq!(
            c.unavailable_levels,
            crate::rendering::model_lod_level::forced_unavailable_levels(2)
        );
    }

    /// 0x00631E19: a pool member, a placeable, OBJECT_INVALID and an id of nothing are not in the list: nothing changes.
    #[test]
    fn remove_non_party_follower_0x006613e0_leaves_ids_not_listed() {
        let (mut w, hero, dogs) = non_party_followers(1);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        let class = w.get(hero).unwrap().lod_class;
        for o in [hero, thing, OBJECT_INVALID, 9999] {
            assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]).is_empty(), "{o}");
            assert_eq!(w.party_state.non_party, dogs, "{o}");
        }
        assert_eq!(w.get(hero).unwrap().lod_class, class);
    }

    /// The journal's conversations: lines go to the newest record, none without one, the player's with speaker 0, and the
    /// 26th record lets the oldest go (Journal+0x19C = 25, 0x006F4A40).
    #[test]
    fn the_journal_keeps_25_conversations_newest_first() {
        let mut j = crate::world::plots::journal::Journal::default();
        j.add_conversation_line(5, 6);
        assert!(j.conversations.is_empty());
        j.begin_conversation();
        j.add_conversation_line(100, 7);
        j.add_player_line(8);
        assert_eq!(j.conversations, [vec![[100, 7, 0], [0, 8, 1]]]);
        for i in 0..30 {
            j.begin_conversation();
            j.add_conversation_line(i, i);
        }
        assert_eq!(j.conversations.len(), 25);
        assert_eq!(j.conversations[0], [[29, 29, 0]]);
        assert_eq!(j.conversations[24], [[5, 5, 0]]);
    }

    /// AdjustFollowerApproval(bNotify) queues the notice for a pool member, record or not, with the raw amount; a creature
    /// outside the pool gets none (Party.md). Each call is its own notice, in order: the merging is AddApprovalChange's
    /// (0x006298F0), which takes them one at a time.
    #[test]
    fn approval_notices() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
        // No record: nothing changes, the notice is queued all the same. No notify, no zero amount: none.
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(0), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(stranger), I(9), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert_eq!(w.interface.approval_notices, [(f, 5)]);
        // The raw amount past the clamp, each call queued as it came.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(200), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-205), I(1)]);
        assert_eq!(take_approval_notices(&mut w), [(f, 5), (f, 200), (f, -205)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// Runs AdjustFollowerApproval with `args` arguments on a machine holding `stack` (its last cell on top), as the exe's
    /// handler is entered.
    fn adjust_approval_on(w: &mut World, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            ADJUST_FOLLOWER_APPROVAL,
            args,
        );
        (r, m.stack().to_vec())
    }

    /// A world with `f` in the pool (AVAILABLE) and its approval enabled.
    fn approving_follower() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        (w, hero, f)
    }

    /// 0x006610E5-0x0066110B: the object then the amount; either pop failing is 0xFFFFFD81, an error, and nothing changes.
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

    /// 0x0066110D `CMP argc,2 / JLE`: with 2 arguments bNotify is not popped and stays 0 (0x006610DD): the approval changes,
    /// no notice; with 3 its pop failing is the error.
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

    /// 0x0066112E-0x00661135: with no party, neither the approval nor a notice changes; the command answers 0.
    #[test]
    fn adjustfollowerapproval_0x006610d0_does_nothing_with_no_party() {
        let (mut w, _, f) = approving_follower();
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = adjust_approval_on(&mut w, &[I(1), I(5), O(f)], 3);
        assert_eq!(r, Ok(()));
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x00661142 `ModifyFollowerApproval(id, amount)`: an enabled follower's approval moves by the amount within
    /// -APPROVAL..APPROVAL; one with approval not enabled keeps 0.
    #[test]
    fn adjustfollowerapproval_0x006610d0_modifies_an_enabled_followers_approval_within_its_range() {
        let (mut w, hero, f) = approving_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(AVAILABLE)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(30), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(30)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-45), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-15)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(500), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-500), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(10), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(g)]), [I(0)]);
    }

    /// 0x0066115F-0x00661182: bNotify set and the creature in the pool: the notice with the raw amount, past the clamp, record
    /// or not; a creature outside the pool gets none.
    #[test]
    fn adjustfollowerapproval_0x006610d0_notifies_a_pool_member_with_the_raw_amount() {
        let (mut w, hero, f) = approving_follower();
        let unrecorded = w.add(ObjectType::Creature, "u", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(unrecorded), I(AVAILABLE)]);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(250), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(unrecorded), I(4), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(stranger), I(9), I(1)]);
        assert_eq!(take_approval_notices(&mut w), [(f, 250), (unrecorded, 4)]);
    }

    /// 0x00661147-0x0066114C: bNotify 0 queues no notice, though the approval changes.
    #[test]
    fn adjustfollowerapproval_0x006610d0_no_notice_without_bnotify() {
        let (mut w, hero, f) = approving_follower();
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(8), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(8)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x00661187 `XOR EAX,EAX`: once its values are popped the command answers 0 and pushes nothing, notice or not.
    #[test]
    fn adjustfollowerapproval_0x006610d0_returns_success_and_pushes_nothing() {
        let (mut w, _, f) = approving_follower();
        let (r, stack) = adjust_approval_on(&mut w, &[I(1), I(5), O(f)], 3);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        let (r, stack) = adjust_approval_on(&mut w, &[I(0), I(5), O(OBJECT_INVALID)], 3);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// Runs GetFollowerApproval on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn get_approval_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            GET_FOLLOWER_APPROVAL,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x0066119B-0x006611A4: the object's pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error;
    /// nothing is pushed over what was there.
    #[test]
    fn getfollowerapproval_0x00661190_a_failed_pop_is_an_error_and_pushes_nothing() {
        let (mut w, _, _) = approving(30);
        let (r, stack) = get_approval_on(&mut w, &[]);
        assert!(r.is_err());
        assert!(stack.is_empty());
        let (r, _) = get_approval_on(&mut w, &[I(7)]);
        assert!(r.is_err());
    }

    /// 0x006611B3-0x006611BE: with no party the 0 set at 0x006611BA is pushed, though the follower's record holds 30.
    #[test]
    fn getfollowerapproval_0x00661190_answers_0_with_no_party() {
        let (mut w, _, f) = approving(30);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = get_approval_on(&mut w, &[O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(0)]);
    }

    /// 0x006611C4: with a party the record's approval is pushed; a creature with no record, and an invalid id, answer 0.
    #[test]
    fn getfollowerapproval_0x00661190_answers_the_records_approval_or_0() {
        let (mut w, hero, f) = approving(-20);
        let other = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        assert_eq!(approval_of(&mut w, hero, f), [I(-20)]);
        assert_eq!(approval_of(&mut w, hero, other), [I(0)]);
        assert_eq!(approval_of(&mut w, hero, OBJECT_INVALID), [I(0)]);
    }

    /// Runs SetFollowerApprovalEnabled on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_approval_enabled_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            SET_FOLLOWER_APPROVAL_ENABLED,
            2,
        );
        (r, m.stack().to_vec())
    }

    /// The ids of the approval records the party keeps.
    fn record_ids(w: &World) -> Vec<i32> {
        approval_records(w).into_iter().map(|(id, _, _)| id).collect()
    }

    /// 0x006611FE-0x00661223: the object then the int; either pop failing is 0xFFFFFD81, an error, and no record is made.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_a_failed_pop_is_an_error_and_changes_nothing() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let (r, _) = set_approval_enabled_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_approval_enabled_on(&mut w, &[O(f)]);
        assert!(r.is_err());
        // The int on top where the object is popped first.
        let (r, _) = set_approval_enabled_on(&mut w, &[O(f), I(1)]);
        assert!(r.is_err());
        assert!(record_ids(&w).is_empty());
    }

    /// 0x0066122B-0x00661232: with no party no record is made or deleted; the command answers 0.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_does_nothing_with_no_party() {
        let (mut w, _, f) = approving(30);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = set_approval_enabled_on(&mut w, &[I(0), O(f)]);
        assert_eq!(r, Ok(()));
        let (r, _) = set_approval_enabled_on(&mut w, &[I(1), O(g)]);
        assert_eq!(r, Ok(()));
        assert_eq!(record_ids(&w), [f as i32]);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
    }

    /// 0x0066123C `SETNZ`: any non-zero int (-1, 2) enables; a follower with no record gets one at 0, one with a record
    /// keeps it and its approval.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_enabling_makes_a_record_at_0_or_keeps_one() {
        let (mut w, hero, f) = approving(30);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let h = w.add(ObjectType::Creature, "h", "", w.module(), Vec3::ZERO);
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

    /// 0x00661243 with 0: the record is deleted; GetFollowerApproval answers 0 and AdjustFollowerApproval no longer changes
    /// it.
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

    /// 0x00661248 `XOR EAX,EAX`: once both are popped the command answers 0 and pushes nothing, over the cells beneath.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_returns_success_and_pushes_nothing() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let (r, stack) = set_approval_enabled_on(&mut w, &[I(5), I(1), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(5)]);
    }

    /// 0x006611D0-0x006611DE: once the object is popped exactly one int is pushed, over the cells beneath, and the command
    /// succeeds.
    #[test]
    fn getfollowerapproval_0x00661190_pushes_one_int_and_succeeds() {
        let (mut w, _, f) = approving(12);
        let (r, stack) = get_approval_on(&mut w, &[I(5), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(5), I(12)]);
    }

    /// The follower's record gets the strref as its description (the LocString copied into +0x78, 0x0063134B..0x00631382).
    #[test]
    fn set_follower_approval_description_0x00631290_writes_the_records_description() {
        let (mut w, hero, f) = approving(0);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(1234))]);
    }

    /// A second call replaces the description: the last strref given is kept.
    #[test]
    fn set_follower_approval_description_0x00631290_replaces_an_earlier_one() {
        let (mut w, hero, f) = approving(0);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(77)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(77))]);
    }

    /// Only the description changes: the record's approval and its place in the list stay.
    #[test]
    fn set_follower_approval_description_0x00631290_keeps_approval_and_order() {
        let (mut w, hero, f) = approving(-40);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(25), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(6)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-40)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(25)]);
        assert_eq!(
            approval_records(&w),
            [(f as i32, -40, Some(6)), (g as i32, 25, Some(5))]
        );
    }

    /// Only the named follower's record changes (the walk stops at the id equal to the one given, 0x0063130C).
    #[test]
    fn set_follower_approval_description_0x00631290_leaves_other_records() {
        let (mut w, hero, f) = approving(0);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(3)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(9)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(3)), (g as i32, 0, Some(9))]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(11)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(3)), (g as i32, 0, Some(11))]);
    }

    /// Runs SetFollowerApprovalDescription on a machine holding `stack` (its last cell on top), as the exe's handler is
    /// entered.
    fn set_description_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            2,
        );
        (r, m.stack().to_vec())
    }

    /// 0x0066127F then 0x006612AB: the object is popped first, then the int; the handler pushes nothing.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_pops_the_object_then_the_int() {
        let (mut w, _, f) = approving(0);
        let (r, stack) = set_description_on(&mut w, &[I(42), O(f)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(42))]);
    }

    /// 0x00661288: either pop failing is 0xFFFFFD81, an error, and no description is written.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_a_failed_pop_is_an_error_and_writes_nothing() {
        let (mut w, _, f) = approving(0);
        let (r, _) = set_description_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_description_on(&mut w, &[O(f)]);
        assert!(r.is_err());
        // The int on top where the object is popped first.
        let (r, _) = set_description_on(&mut w, &[O(f), I(42)]);
        assert!(r.is_err());
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// 0x006612BA-0x006612C3: with no party nothing is written; the command answers 0.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_writes_nothing_with_no_party() {
        let (mut w, _, f) = approving(30);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = set_description_on(&mut w, &[I(42), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(approval_records(&w), [(f as i32, 30, None)]);
    }

    /// A record kept for an id no creature has is in the exe's list (+0x300) too: the match at 0x0063130C finds it and its
    /// description is written, its approval and place kept.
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
        assert_eq!(approval_records(&w), [(f as i32, 10, None), (none, 0, Some(88))]);
    }

    #[test]
    fn money() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(150), O(hero), I(1)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-50), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(100)]);
        // Money::Add (0x007C9FE0) does not clamp: a debit may take the purse below 0. No notice with bNotify 0.
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-500), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-400)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(7), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7)]);
        // SetCreatureMoney does not clamp (inventory.md, 0x0066AA00).
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(-5), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-5)]);
        // The party pool's purse is one; a creature outside it has its own; a placeable none.
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(3), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(f)]), [I(40)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(9), O(chest), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(chest)]), [I(0)]);
        // Joining the pool, a creature's own money goes into the party's purse.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(43)]);
        // Changing state within the pool moves nothing more.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(43)]);
    }

    /// GETGOLD (0x0066A980) on a creature outside the pool: its own purse (+0xBF0 -> +0x28 -> +0x90) as stored, pushed at
    /// 0x0066A9E1, a negative total too.
    #[test]
    fn getgold_0x0066a980_pushes_a_creatures_own_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(0)]);
        for coppers in [12, -7, i32::MAX] {
            w.set_money(stranger, coppers);
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(coppers)]);
        }
    }

    /// 0x0066A980 on a member of the party pool: its inventory (+0x28) is the party's, so the hero and every pool member,
    /// active or parked, answer the one shared total; a creature outside the pool keeps its own.
    #[test]
    fn getgold_0x0066a980_a_pool_member_pushes_the_partys_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, ACTIVE);
        set_follower_state(&mut w, g, AVAILABLE);
        w.set_money(stranger, 3);
        w.set_money(hero, 75);
        for o in [hero, f, g] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(75)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
    }

    /// 0x0066A980 on what is no creature: `GetCreatureById` (0x005D58C0) finds none, the JZ at 0x0066A9B4 skips the reads,
    /// and the 0 in ESI (0x0066A98D) is pushed, though a placeable holds money of its own.
    #[test]
    fn getgold_0x0066a980_pushes_0_for_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(chest, 9);
        assert_eq!(w.money(chest), 9);
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0066A980 pops one object (0x0066A98F) and pushes one int (0x0066A9E1): a value beneath its argument stays, under
    /// the answer, for a creature and for anything else.
    #[test]
    fn getgold_0x0066a980_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_CREATURE_MONEY,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(hero, 40);
        let (result, stack) = run(&mut w, hero, &[O(hero), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(40)]);
        let (result, stack) = run(&mut w, hero, &[O(chest), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// 0x0066A980 only reads the attribute (`SmartData::Attribute::Get` 0x0053CC40): the total, the attribute's changed
    /// mark and the notices are as they were.
    #[test]
    fn getgold_0x0066a980_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        w.set_money(hero, 40);
        w.party_state.money_changed.clear();
        let _ = take_alert_requests(&mut w);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
        }
        assert_eq!(w.money(hero), 40);
        assert!(w.party_state.money_changed.is_empty());
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): `Money::Subtract(old)` then `Money::Add(new)` (0x0066AAB0, 0x0066AACD) leave the total
    /// exactly the amount given, with no clamp, whatever it held before.
    #[test]
    fn setgold_0x0066aa00_sets_the_total_as_given() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(250), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(250)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(-30), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-30)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(0)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MAX)]);
    }

    /// SETGOLD (0x0066AA00): a party pool member's inventory (+0xBF0) is the party's, so setting a member's money sets
    /// the purse the hero and every member read, an active member's or one at camp.
    #[test]
    fn setgold_0x0066aa00_on_a_pool_member_sets_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(60), O(active), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(60)]);
        }
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(15), O(camp), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(15)]);
        }
    }

    /// SETGOLD (0x0066AA00): a creature outside the pool has an inventory, and money, of its own; setting it leaves the
    /// party's purse as it was.
    #[test]
    fn setgold_0x0066aa00_on_a_stranger_leaves_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(80), O(hero), I(0)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(5), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(5)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(80)]);
    }

    /// SETGOLD (0x0066AA00): `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID, and
    /// the JZ at 0x0066AA6E skips everything: no purse changes and no notice, bNotify set or not.
    #[test]
    fn setgold_0x0066aa00_on_a_non_creature_does_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(20), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        for o in [chest, OBJECT_INVALID] {
            assert!(call(&mut w, hero, SET_CREATURE_MONEY, &[I(99), O(o), I(1)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(20)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): for an active party member with bNotify set and a changed total, one
    /// `Notifications::AddMoney(new - old)` (0x0066AB09 to 0x0066AB16): a fall is a negative change.
    #[test]
    fn setgold_0x0066aa00_notifies_the_change_for_an_active_member() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(130), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(30)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(member), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-90)]);
    }

    /// SETGOLD (0x0066AA00): no notice with bNotify 0 (0x0066AAF6), with the total unchanged (0x0066AAFC), or for a
    /// creature `IsInParty` (0x00631830 at 0x0066AAE8) does not answer for: a stranger, or a pool member at camp; the
    /// money is still set.
    #[test]
    fn setgold_0x0066aa00_gives_no_notice_without_notify_change_or_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(50), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(70), O(hero), I(0)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(70)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(70), O(hero), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(9), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(9)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(12), O(camp), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(12)]);
    }

    /// SETGOLD (0x0066AA00): the notice's change is a 32-bit `SUB EDX,EBX` (0x0066AB0D): from i32::MIN to i32::MAX it
    /// wraps to -1.
    #[test]
    fn setgold_0x0066aa00_change_wraps_in_32_bits() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MIN), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MAX)]);
    }

    /// ADDGOLD (0x0066AB30): `Money::Add` (0x007C9FE0 at 0x0066ABBC) adds the amount to the total with no clamp: a debit
    /// takes the purse below 0.
    #[test]
    fn addgold_0x0066ab30_adds_with_no_clamp() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(30), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(25), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(55)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-80), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-25)]);
    }

    /// ADDGOLD (0x0066AB30): `Money::Add`'s sum is a 32-bit ADD (0x007C9FF8): i32::MAX plus 1 is i32::MIN.
    #[test]
    fn addgold_0x0066ab30_sum_wraps_in_32_bits() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(1), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MIN)]);
    }

    /// ADDGOLD (0x0066AB30): a pool member's inventory (+0xBF0) is the party's: an add to an active member or one at
    /// camp raises the one purse every member and the hero read.
    #[test]
    fn addgold_0x0066ab30_on_a_pool_member_adds_to_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(10), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(active), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(7), O(camp), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(22)]);
        }
    }

    /// ADDGOLD (0x0066AB30): a creature outside the pool has a purse of its own; an add to it leaves the party's.
    #[test]
    fn addgold_0x0066ab30_on_a_stranger_leaves_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(6), O(stranger), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(4), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(10)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
    }

    /// ADDGOLD (0x0066AB30): `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID; the
    /// JZ at 0x0066AB9E skips the add and the notice.
    #[test]
    fn addgold_0x0066ab30_on_a_non_creature_does_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(20), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        for o in [chest, OBJECT_INVALID] {
            assert!(call(&mut w, hero, ADD_CREATURE_MONEY, &[I(9), O(o), I(1)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(20)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// ADDGOLD (0x0066AB30): an active member, bNotify set and an amount not 0: one `Notifications::AddMoney(amount)`
    /// (0x0066ABF9 to 0x0066AC04), the amount as given, a debit's negative; not the change of the total.
    #[test]
    fn addgold_0x0066ab30_notifies_the_amount_for_an_active_member() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(12), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(12)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-30), O(member), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-30)]);
        // From i32::MAX the total wraps, the notice is still the amount.
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(2), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(2)]);
    }

    /// ADDGOLD (0x0066AB30): no notice with bNotify 0 (0x0066ABE5), an amount of 0 (0x0066ABEC), or a creature
    /// `IsInParty` (0x00631830, the JZ at 0x0066ABDE) does not answer for: a stranger, a pool member at camp. The money
    /// is still added.
    #[test]
    fn addgold_0x0066ab30_gives_no_notice_without_notify_amount_or_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(50), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(hero), I(0)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(55)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(0), O(hero), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(3), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(4), O(camp), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(59)]);
    }

    /// ADDGOLD (0x0066AB30) pops the amount (0x0066AB4D), the object (0x0066AB6C), then bNotify (0x0066AB80).
    #[test]
    fn addgold_0x0066ab30_pops_amount_object_then_notify() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(8), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(8)]);
        assert_eq!(take_alert_requests(&mut w), [Money(8)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60): `PartyTactics::Of` (0x007AD0D0) finds tactics for a pool member, active or at camp,
    /// and its Enabled byte (+0x5C, read at 0x0066AC96) is pushed as 1 while the AI is on.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_1_for_a_pool_member_with_ai_on() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(1)], "creature {o}");
        }
    }

    /// ISPARTYAIENABLED (0x0066AC60): the pushed int is the tactics' Enabled as it stands: 0 once the AI is switched off,
    /// 1 again once it is back on.
    #[test]
    fn ispartyaienabled_0x0066ac60_follows_the_ai_switch() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        set_party_ai(&mut w, f, false);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(hero)]), [I(1)]);
        set_party_ai(&mut w, f, true);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60): with no tactics (`PartyTactics::Of` null: a creature outside the pool, a placeable,
    /// OBJECT_INVALID) the JZ at 0x0066AC91 keeps the 0 set at 0x0066AC6D.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_0_without_tactics() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [stranger, chest, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(0)], "object {o}");
        }
    }

    /// ISPARTYAIENABLED (0x0066AC60): a creature removed from the pool has no tactics, so 0 though its AI was never
    /// switched off; joining again gives 1.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_0_after_leaving_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60) pops one object (0x0066AC6F) and pushes one int (0x0066ACA5); asking changes
    /// neither the switch nor the creature's place in the party.
    #[test]
    fn ispartyaienabled_0x0066ac60_pushes_one_int_and_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        set_party_ai(&mut w, f, false);
        let state = follower_state(&w, f);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        }
        assert!(!party_ai(&w, f));
        assert_eq!(follower_state(&w, f), state);
        assert!(in_pool(&w, f));
    }

    /// SETGOLD (0x0066AA00) pops the amount (0x0066AA1D), the object (0x0066AA3C), then bNotify (0x0066AA50).
    #[test]
    fn setgold_0x0066aa00_pops_amount_object_then_notify() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(7), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7)]);
        assert_eq!(take_alert_requests(&mut w), [Money(7)]);
    }

    #[test]
    fn followers_join_lead_and_approve() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "follower", "", w.module(), Vec3::ZERO);
        let party = |w: &mut World| call(w, hero, GET_PARTY_LIST, &[O(hero)]);
        assert_eq!(party(&mut w), [Value::array(0x43, vec![O(hero)])]);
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
        assert_eq!(party(&mut w), [Value::array(0x43, vec![O(hero), O(f)])]);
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
            [Value::array(0x43, vec![O(hero), O(f)])]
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
        assert!(!w.get(f).unwrap().state.contains_key("approval_description"));
        // Following outside the party: not for one in the pool; out of it, added and made
        // active. Removed, it stays active.
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        w.get_mut(f).unwrap().active = false;
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(1)]);
        assert!(w.get(f).unwrap().active);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(f)]);
        assert!(w.party_state.non_party.is_empty());
        assert!(w.get(f).unwrap().active);
        // The heartbeat is kept until ended.
        call(&mut w, hero, INIT_HEARTBEAT, &[O(f), Value::Float(2.0)]);
        assert_eq!(w.get(f).unwrap().creature.heartbeat, Some(2.0));
        call(&mut w, hero, END_HEARTBEAT, &[O(f)]);
        assert_eq!(w.get(f).unwrap().creature.heartbeat, None);
    }

    #[test]
    fn init_heartbeat_keeps_the_interval_as_given() {
        // ForScript_InitHeartbeat (0x0069F440): FLD/FSTP of the float to +0xC98, with no clamp or rounding.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for interval in [2.5, 0.0, -3.0, 0.1] {
            call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(interval)]);
            assert_eq!(w.get(c).unwrap().creature.heartbeat, Some(interval));
        }
    }

    #[test]
    fn init_heartbeat_resets_the_running_sum() {
        // FLDZ/FSTP to +0xC9C: the sum toward an earlier heartbeat is discarded.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.heartbeat = Some(1.0);
        w.get_mut(c).unwrap().creature.timers.heartbeat_s = 0.9;
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
    }

    #[test]
    fn init_heartbeat_makes_the_next_heartbeat_wait_a_whole_interval() {
        // With the sum reset, the update's heartbeat (0x006BE889) counts from 0: half an interval later the sum is
        // that half, not past the interval, where 0.9 + 0.5 would have fired and reset it.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.heartbeat = Some(1.0);
        w.get_mut(c).unwrap().creature.timers.heartbeat_s = 0.9;
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::game::creature_update::heartbeat(&mut w, c, 500.0);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.5);
    }

    /// InitHeartbeat (0x00666380) looks the id up with `GetCreatureById` (0x005D58C0 at 0x006663B4): a placeable, the
    /// module, OBJECT_INVALID and an id with no object find no creature, and the JZ at 0x006663E3 skips 0x0069F440.
    #[test]
    fn init_heartbeat_0x00666380_does_nothing_on_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.get_mut(chest).unwrap().creature.timers.heartbeat_s = 0.7;
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            call(&mut w, hero, INIT_HEARTBEAT, &[O(o), Value::Float(2.0)]);
        }
        let chest = w.get(chest).unwrap();
        assert_eq!(chest.creature.heartbeat, None);
        assert_eq!(chest.creature.timers.heartbeat_s, 0.7);
        assert_eq!(w.get(module).unwrap().creature.heartbeat, None);
    }

    /// EndHeartbeat (0x00666400) on a creature: ForScript_EndHeartbeat (0x0069F460) makes the interval 0, which the
    /// update's heartbeat (0x006BE889, `> 0` only) never counts toward: however long the update, no sum gathers.
    #[test]
    fn end_heartbeat_0x00666400_stops_the_creatures_heartbeat() {
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        call(&mut w, hero, END_HEARTBEAT, &[O(c)]);
        assert!(w.get(c).unwrap().creature.heartbeat.is_none_or(|i| i == 0.0));
        crate::game::creature_update::heartbeat(&mut w, c, 5000.0);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
    }

    /// 0x0069F460's FSTP to +0xC9C: the sum gathered toward the next heartbeat is 0 after EndHeartbeat, so a heartbeat
    /// begun again counts from 0 (half an interval later the sum is that half).
    #[test]
    fn end_heartbeat_0x00666400_resets_the_running_sum() {
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        w.get_mut(c).unwrap().creature.timers.heartbeat_s = 0.9;
        call(&mut w, hero, END_HEARTBEAT, &[O(c)]);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::game::creature_update::heartbeat(&mut w, c, 500.0);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.5);
    }

    /// 0x00666400 looks the id up with `GetCreatureById` (0x005D58C0 at 0x0066642F): a placeable, OBJECT_INVALID and an
    /// id with no object find no creature, and the JZ at 0x00666436 skips 0x0069F460.
    #[test]
    fn end_heartbeat_0x00666400_does_nothing_on_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        {
            let o = w.get_mut(chest).unwrap();
            o.creature.heartbeat = Some(2.0);
            o.creature.timers.heartbeat_s = 0.7;
        }
        for o in [chest, OBJECT_INVALID, 9999] {
            call(&mut w, hero, END_HEARTBEAT, &[O(o)]);
        }
        let chest = w.get(chest).unwrap();
        assert_eq!(chest.creature.heartbeat, Some(2.0));
        assert_eq!(chest.creature.timers.heartbeat_s, 0.7);
    }

    /// 0x00666400 pops one object (0x00666413) and pushes nothing (it returns 0 at 0x0066643F): a value beneath its
    /// argument stays on the stack, for a creature and for anything else.
    #[test]
    fn end_heartbeat_0x00666400_pops_one_object_and_pushes_nothing() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: END_HEARTBEAT,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [c, chest] {
            let (result, stack) = run(&mut w, hero, &[O(o), I(5)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(5)]);
        }
    }

    /// 0x00666380 pops the object (0x00666395) and then the float (0x006663CC) and pushes nothing (it returns 0 at
    /// 0x006663F4): a value beneath its two arguments stays on the stack, for a creature and for anything else.
    #[test]
    fn init_heartbeat_0x00666380_pops_object_then_float_and_pushes_nothing() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: INIT_HEARTBEAT,
                args: 2,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        let (result, stack) = run(&mut w, hero, &[O(c), Value::Float(3.0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(w.get(c).unwrap().creature.heartbeat, Some(3.0));
        let (result, stack) = run(&mut w, hero, &[O(chest), Value::Float(3.0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    #[test]
    fn sub_state_locked_following_and_control() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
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

    #[test]
    fn leader_control_and_party_ai() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // SetPartyLeader: any creature leads, control unchanged; a placeable does not.
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(stranger)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(door)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        // SetPrimaryControlled: control, the lead left (#34: the switch only compares it); a
        // placeable changes nothing (the exe crashes); a dead member is made controllable, not
        // controlled.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(door)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        w.set_dead_for_test(b, true);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(b), I(0)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        assert_eq!(w.get(b).unwrap().state["controllable"], 1);
        // The controlled made uncontrollable: the first of the party controllable and alive
        // (the hero), not the dead.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // SetControllable on a placeable keeps nothing.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(door), I(0)]);
        assert!(!w.get(door).unwrap().state.contains_key("controllable"));
        // IsPartyAIEnabled: a pool member's tactics' Enabled; FALSE for anything with no tactics.
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(a)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(door)]), [I(0)]);
    }

    /// AddToParty (0x0065E560) with the client's party: SetFollowerState(o, ACTIVE) (`PUSH 0x1` at 0x0065E5AF, CALL
    /// 0x0063B9A0 at 0x0065E5B2): a creature outside the pool joins the pool and the active party, ACTIVE.
    #[test]
    fn add_to_party_0x0065e560_makes_a_newcomer_an_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
        assert_eq!(follower_state(&w, g), ACTIVE);
        assert!(in_pool(&w, g));
        assert!(in_party(&w, g));
        assert_eq!(members(&w), [hero, g]);
    }

    /// 0x0065E560 on a pool member out of the active party (AVAILABLE): ACTIVE brings it back into the party.
    #[test]
    fn add_to_party_0x0065e560_brings_a_pooled_follower_into_the_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(!in_party(&w, f));
        call(&mut w, hero, ADD_TO_PARTY, &[O(f), O(hero)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(members(&w), [hero, f]);
    }

    /// 0x0065E560 acts on the first object popped (0x0065E56D into [ESP], passed at 0x0065E5AC); the second (0x0065E58C,
    /// [ESP+4]) is never read: whatever it is, only the first joins, and the second is left as it was.
    #[test]
    fn add_to_party_0x0065e560_uses_the_first_object_only() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let h = w.add(ObjectType::Creature, "h", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(h)]);
        assert!(in_party(&w, g));
        assert!(!in_pool(&w, h));
        assert_eq!(follower_state(&w, h), 0);
        let k = w.add(ObjectType::Creature, "k", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_TO_PARTY, &[O(k), O(OBJECT_INVALID)]);
        assert!(in_party(&w, k));
        assert_eq!(members(&w), [hero, g, k]);
    }

    /// 0x0065E560 with no client party (the JZs at 0x0065E5A3 and 0x0065E5AA skip the call): nothing changes, the creature
    /// stays outside the pool and the party.
    #[test]
    fn add_to_party_0x0065e560_does_nothing_with_no_party() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let pool_before = pool(&w);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
        assert_eq!(follower_state(&w, g), 0);
        assert!(!in_pool(&w, g));
        assert!(!in_party(&w, g));
        assert_eq!(pool(&w), pool_before);
    }

    /// 0x0065E560 answers 0 (`XOR EAX,EAX` at 0x0065E5B7) and pushes nothing, with a party and without one.
    #[test]
    fn add_to_party_0x0065e560_pushes_no_value() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        assert!(call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]).is_empty());
        let party = w.party();
        w.destroy(party);
        let k = w.add(ObjectType::Creature, "k", "", w.module(), Vec3::ZERO);
        assert!(call(&mut w, hero, ADD_TO_PARTY, &[O(k), O(hero)]).is_empty());
    }

    /// RemoveFromParty (0x0065E5C0) with the client's party: SetFollowerState(o, 0) (`PUSH 0x0` at 0x0065E5FF, CALL
    /// 0x0063B9A0 at 0x0065E602): a member not the sole one leaves the active party and the pool, its state 0.
    #[test]
    fn remove_from_party_0x0065e5c0_takes_a_member_out_of_party_and_pool() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert!(!in_party(&w, f));
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
    }

    /// 0x0065E5C0 on a pool member outside the active party (AVAILABLE): state 0's `Remove` answers true for it, so it
    /// leaves the pool too.
    #[test]
    fn remove_from_party_0x0065e5c0_takes_a_parked_follower_out_of_the_pool() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(in_pool(&w, f));
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(pool(&w), [hero]);
    }

    /// 0x0065E5C0 through SetFollowerState's refusals: the hero never leaves the pool (`RemoveFromPartyPool` 0x0063B8B0),
    /// and the active party's sole member stays in it (`CCParty::Remove` 0x006377E0).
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

    /// 0x0065E5C0 with no client party (the JZs at 0x0065E5F3 and 0x0065E5FA skip the call): nothing changes, the member
    /// stays ACTIVE in the pool.
    #[test]
    fn remove_from_party_0x0065e5c0_does_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let pool_before = pool(&w);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert!(in_pool(&w, f));
        assert_eq!(pool(&w), pool_before);
    }

    /// 0x0065E5C0 answers 0 (`XOR EAX,EAX` at 0x0065E607) and pushes nothing, with a party and without one.
    #[test]
    fn remove_from_party_0x0065e5c0_pushes_no_value() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]).is_empty());
        let party = w.party();
        w.destroy(party);
        assert!(call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]).is_empty());
    }

    /// SetFollowerState's handler (0x0065E6E0) pops the object (0x0065E732), then the state (0x0065E750), and with the
    /// client's party calls `ScriptBackend::SetFollowerState` with both (CALL 0x0063B9A0 at 0x0065E9B4): ACTIVE puts a
    /// newcomer in the pool and the active party.
    #[test]
    fn set_follower_state_0x0065e6e0_active_makes_a_newcomer_a_member() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
        assert_eq!(follower_state(&w, g), ACTIVE);
        assert!(in_pool(&w, g));
        assert_eq!(members(&w), [hero, g]);
    }

    /// 0x0065E6E0 passes the state as given: AVAILABLE parks a member in the pool, and 0 then takes it out of the pool.
    #[test]
    fn set_follower_state_0x0065e6e0_passes_the_state_as_given() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(follower_state(&w, f), AVAILABLE);
        assert!(in_pool(&w, f));
        assert!(!in_party(&w, f));
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(members(&w), [hero]);
    }

    /// 0x0065E6E0 with no client party (the JZs to 0x0065E9B9 at 0x0065E767 and 0x0065E776): SetFollowerState is skipped,
    /// so a member stays ACTIVE in the pool and a newcomer stays outside it.
    #[test]
    fn set_follower_state_0x0065e6e0_does_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let pool_before = pool(&w);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(follower_state(&w, g), 0);
        assert!(!in_pool(&w, g));
        assert_eq!(pool(&w), pool_before);
    }

    /// 0x0065E6E0's telemetry branch (the pool join 'FJON' and leave 'FLEV' kinds) always ends at the call (0x0065E9A8): a
    /// join and a leave by the script leave the party just as `ScriptBackend::SetFollowerState` alone does.
    #[test]
    fn set_follower_state_0x0065e6e0_ends_as_set_follower_state_alone() {
        let script = |states: &[i32]| {
            let mut w = World::default();
            let hero = w.hero();
            let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
            for &s in states {
                call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(s)]);
            }
            (members(&w), pool(&w), follower_state(&w, g), in_pool(&w, g))
        };
        let host = |states: &[i32]| {
            let mut w = World::default();
            let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
            for &s in states {
                set_follower_state(&mut w, g, s);
            }
            (members(&w), pool(&w), follower_state(&w, g), in_pool(&w, g))
        };
        for states in [&[ACTIVE][..], &[ACTIVE, 0], &[AVAILABLE], &[ACTIVE, AVAILABLE, ACTIVE]] {
            assert_eq!(script(states), host(states), "states {states:?}");
        }
    }

    /// 0x0065E6E0 pushes nothing (`XOR EAX,EAX` at 0x0065E9B9), with a party and without one.
    #[test]
    fn set_follower_state_0x0065e6e0_pushes_no_value() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]).is_empty());
        let party = w.party();
        w.destroy(party);
        assert!(call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]).is_empty());
    }

    #[test]
    fn unavailable_and_suspended_followers_stay_in_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let jowan = w.add(ObjectType::Creature, "bhm100cr_jowan", "", w.module(), Vec3::ZERO);
        let lily = w.add(ObjectType::Creature, "bhm200cr_lily", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(ACTIVE)]);
        // JOWAN_BETRAYED: both UNAVAILABLE, out of the party, in its pool still; one SUSPENDED
        // alike. LOADING (6) changes nothing; INVALID takes it out of the pool.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(UNAVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(SUSPENDED)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(
            call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
            [Value::array(0x43, vec![O(hero), O(jowan), O(lily)])]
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
        let mut w = World::default();
        let hero = w.hero();
        let alistair = w.add(ObjectType::Creature, "gen00fl_alistair", "", w.module(), Vec3::ZERO);
        w.set_hostile(0, 4, true);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(AVAILABLE)]);
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
        assert!(!w.hostile(crate::game::combat::perception::group(&w, alistair), 4));
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
        assert_eq!(crate::game::combat::perception::group(&w, alistair), 0);
        assert!(w.hostile(crate::game::combat::perception::group(&w, alistair), 4));
        // Already a member: a script's SetGroupId stands through ACTIVE again (the join skips a
        // creature already in the party's lists).
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
        assert_eq!(crate::game::combat::perception::group(&w, alistair), 5);
        // Out of the party again, the scripts' own group (FRIENDLY) is theirs to set.
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(UNAVAILABLE)]);
        assert_eq!(crate::game::combat::perception::group(&w, alistair), 2);
    }

    /// The controlled creature's orientation vector in the test of 0x00666650.
    const LEADER_ORIENTATION: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    #[test]
    fn the_follower_would_be_location() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // The hero at the origin facing +y: a in slot 0, b in slot 1, behind and to each side.
        let near = |p: Vec3, q: Vec3| (p - q).to_array().iter().all(|d| d.abs() < 1e-4);
        let spot = would_be_of(&mut w, a, hero, None).unwrap();
        assert!(near(spot, Vec3::new(-1.5, -1.0, 0.0)), "{spot:?}");
        let spot = would_be_of(&mut w, b, hero, None).unwrap();
        assert!(near(spot, Vec3::new(1.5, -1.0, 0.0)), "{spot:?}");
        // One in neither list: -1 (0x00631DE4), past the table; with no host to search, the leader's own place.
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        let spot = would_be_of(&mut w, stranger, hero, None).unwrap();
        assert!(near(spot, Vec3::new(0.0, 0.0, 0.0)), "{spot:?}");
        // The controlled creature itself: the exe answers false (0x00632640 `param_1 != param_2`).
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(would_be_of(&mut w, hero, hero, None), None);
        // The host's free ground replaces the slot's spot (the cleanup of `SlotLocation`).
        let free = w.get(hero).unwrap().position;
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
            &crate::scripting::commands::Functions::new(w),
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
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        (w, hero, area, a)
    }

    /// GetFollowerWouldBeLocation (0x00666650): the position is the spot 0x00632640 -> 0x00760810 gives the follower's
    /// slot behind the controlled creature (MOVAPS at 0x0066671D): slot 0 behind the hero at the origin is to its left.
    #[test]
    fn get_follower_would_be_location_0x00666650_positions_at_the_slots_spot() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        let l = kept_location(&w, &got);
        assert_eq!(Some(l.position), would_be_of(&mut w, a, hero, None));
        let near = |p: Vec3, q: Vec3| (p - q).to_array().iter().all(|d| d.abs() < 1e-4);
        assert!(near(l.position, Vec3::new(-1.5, -1.0, 0.0)), "{:?}", l.position);
    }

    /// 0x00666650: the location holds the controlled creature's area (+0x254 at 0x00666714) and orientation vector
    /// (+0x130, MOVAPS at 0x00666725), not the follower's: a follower in another area and facing elsewhere is answered
    /// with the hero's.
    #[test]
    fn get_follower_would_be_location_0x00666650_takes_the_controlled_creatures_area_and_orientation() {
        let (mut w, hero, area, a) = hero_and_follower_in_area();
        w.get_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "", w.module(), Vec3::ZERO);
        {
            let f = w.get_mut(a).unwrap();
            f.area = elsewhere;
            f.orientation = Vec3::new(1.0, 0.0, 0.0);
        }
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        let l = kept_location(&w, &got);
        assert_eq!((l.area, l.orientation), (area, Some(LEADER_ORIENTATION)));
    }

    /// 0x00666650 for the controlled creature itself: 0x00632640 answers false (its `param_1 != param_2`, 0x00632652) and
    /// the default CScriptLocation (0x007ABD00) is pushed.
    #[test]
    fn get_follower_would_be_location_0x00666650_of_the_controlled_creature_is_the_default_location() {
        let (mut w, hero, _, _) = hero_and_follower_in_area();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        w.get_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(hero)]);
        assert_eq!(kept_location(&w, &got), Location::empty());
    }

    /// 0x00666650 for a creature in neither list: its slot is past the table (0x00760819) and, with no host to search,
    /// the answer is the controlled creature's own place, in its area and with its orientation.
    #[test]
    fn get_follower_would_be_location_0x00666650_past_the_table_is_the_controlled_creatures_place() {
        let (mut w, hero, area, _) = hero_and_follower_in_area();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        w.get_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::new(9.0, 9.0, 0.0));
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(stranger)]);
        let l = kept_location(&w, &got);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(3.0, 4.0, 0.0), Some(LEADER_ORIENTATION))
        );
    }

    /// 0x00666650 pops one object (0x0066668E) and pushes one location (StackPushEngineStructure type 1, 0x00666739): a
    /// value beneath its argument stays, under the answer.
    #[test]
    fn get_follower_would_be_location_0x00666650_pops_one_object_and_pushes_one_location() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        let mut ops: Vec<crate::scripting::machine::Op> = [O(a), I(5)]
            .iter()
            .rev()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: GET_FOLLOWER_WOULD_BE_LOCATION,
            args: 1,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut Functions::new(&mut w));
        assert!(result.is_ok());
        let stack = machine.stack().to_vec();
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], I(5));
        assert!(matches!(stack[1], Value::Engine(_)), "{:?}", stack[1]);
    }

    /// 0x00666650 only reads: the follower stays where it is, the party and the controlled creature are as they were, and
    /// a second call answers the same location.
    #[test]
    fn get_follower_would_be_location_0x00666650_changes_nothing() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        w.get_mut(a).unwrap().position = Vec3::new(7.0, 2.0, 0.0);
        let before = (members(&w), pool(&w), controlled(&w));
        let first = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        let first = kept_location(&w, &first);
        let second = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        assert_eq!(kept_location(&w, &second), first);
        assert_eq!(w.get(a).unwrap().position, Vec3::new(7.0, 2.0, 0.0));
        assert_eq!((members(&w), pool(&w), controlled(&w)), before);
    }

    /// The location a GetFollowerWouldBeLocation call keeps, from the value it pushed.
    fn kept_location(w: &World, got: &[Value]) -> Location {
        let Value::Engine(crate::scripting::value::Engine { id, .. }) = got[0] else {
            panic!("{got:?}")
        };
        let Some(crate::world::state::engine_structures::EngineData::Location(l)) = w.engine(id) else {
            panic!("no location")
        };
        *l
    }

    /// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): the follower's slot is taken about the controlled
    /// creature, `CClientExoApp::GetControlledCreatureId` (0x00632BD6, pushed at 0x00632BE4), not the leader: controlling
    /// another member moves the answer to its formation.
    #[test]
    fn get_follower_formation_position_for_controlled_0x00632bb0_is_about_the_controlled_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::new(10.0, 0.0, 0.0));
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        let about_hero = would_be_of(&mut w, b, hero, None).unwrap();
        set_selection(&mut w, a, false);
        assert_eq!(controlled(&w), a);
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(b)]);
        let l = kept_location(&w, &got);
        let about_a = would_be_of(&mut w, b, a, None).unwrap();
        assert_eq!((l.area, l.position), (area, about_a));
        assert_ne!(l.position, about_hero);
        // The controlled creature itself now answers false (0x00632640's `param_1 != param_2`), the hero does not.
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        assert_eq!(kept_location(&w, &got), Location::empty());
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(hero)]);
        assert_ne!(kept_location(&w, &got), Location::empty());
    }

    /// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): with nobody controlled the id passed is -1
    /// (`GetControlledCreatureId` 0x005D5CAE, `OR EAX,-1`), so there is no leader and the answer is the default location.
    #[test]
    fn get_follower_formation_position_for_controlled_0x00632bb0_with_nobody_controlled_has_no_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        w.party_state.selection = Vec::new();
        assert_eq!(controlled(&w), crate::scripting::value::OBJECT_INVALID);
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        assert_eq!(kept_location(&w, &got), Location::empty());
    }

    #[test]
    fn tactics_rules() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        // Party AI: on for a follower, false for one with no tactics.
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(stranger)]), [I(0)]);
        call(&mut w, hero, SET_NUM_TACTICS, &[O(f), I(3), I(0)]);
        // A row is enabled only with a target, a condition and a command.
        call(
            &mut w,
            hero,
            SET_TACTIC_ENTRY,
            &[O(f), I(1), I(1), I(1), I(2), I(3), I(0)],
        );
        call(
            &mut w,
            hero,
            SET_TACTIC_ENTRY,
            &[O(f), I(2), I(1), I(1), I(0), I(3), I(0)],
        );
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(2)]), [I(0)]);
        // Off: no tactics counted, the rows kept.
        set_party_ai(&mut w, f, false);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
        set_party_ai(&mut w, f, true);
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

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::selection::selection;
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
    use crate::scripting::commands::names::SET_CONTROLLABLE;
    use crate::scripting::commands::names::SET_PARTY_LEADER;
    use crate::scripting::commands::names::SET_PRIMARY_CONTROLLED;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// Runs AddNonPartyFollower on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn add_non_party_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, ADD_NON_PARTY_FOLLOWER, 1);
        (r, m.stack().to_vec())
    }

    /// 0x00661387, 0x006613BE: one object popped, one int pushed over the cell beneath.
    #[test]
    fn add_non_party_follower_0x00661370_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let (r, stack) = add_non_party_on(&mut w, &[I(7), O(dog)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7), I(1)]);
        assert_eq!(w.party_state.non_party, [dog]);
    }

    /// 0x00661390: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; nothing is pushed
    /// or listed.
    #[test]
    fn add_non_party_follower_0x00661370_a_failed_pop_is_an_error_and_adds_nothing() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let (r, stack) = add_non_party_on(&mut w, &[]);
        assert!(r.is_err());
        assert!(stack.is_empty());
        let (r, _) = add_non_party_on(&mut w, &[I(dog as i32)]);
        assert!(r.is_err());
        assert!(w.party_state.non_party.is_empty());
    }

    /// 0x006613A0-0x006613A7: with no party the backend is not called: the 0 set at 0x00661385 is pushed, the creature is
    /// not listed and stays inactive.
    #[test]
    fn add_non_party_follower_0x00661370_answers_0_and_adds_nothing_with_no_party() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().active = false;
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        let (r, stack) = add_non_party_on(&mut w, &[O(dog)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(0)]);
        assert!(w.party_state.non_party.is_empty());
        assert!(!w.get(dog).unwrap().is_active());
    }

    /// Through the command, a creature already listed and a pool member both answer 0 and the list keeps one entry.
    #[test]
    fn add_non_party_follower_0x00661370_answers_0_for_one_listed_or_pooled() {
        let (mut w, area) = world();
        let hero = w.hero();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let f = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(0)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(hero)]), [I(0)]);
        // GetCreatureById answers null for an object that is no creature (0x006342F8): the area.
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(area)]), [I(0)]);
        assert_eq!(w.party_state.non_party, [dog]);
    }

    /// `SetPartyLeader` (0x00636180, script command 625): the talk table's gender is set from the new leader, female when its gender
    /// byte is 2 (0x006361D5, `CTlkTable::SetGender`).
    #[test]
    fn set_party_leader_0x00636180_sets_the_talk_tables_gender_from_the_leader() {
        let (mut w, area) = world();
        let hero = w.hero();
        let woman = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(woman).unwrap().state.insert("gender", 2);
        let man = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(man).unwrap().state.insert("gender", 1);
        assert_eq!(w.party_state.talk_female, None);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(woman)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        assert_eq!(w.party_state.leader, woman);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(man)]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// Runs SetControllable on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_controllable_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, SET_CONTROLLABLE, 2);
        (r, m.stack().to_vec())
    }

    /// 0x00660FFD-0x00661023: the object is popped first, the int second; either pop failing (0x00661006) is the error, and
    /// no creature's flag is written.
    #[test]
    fn setcontrollable_0x00660ff0_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // Nothing on the stack: the object's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[]);
        assert!(r.is_err());
        // The object alone: the int's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[O(c)]);
        assert!(r.is_err());
        assert!(!w.get(c).unwrap().state.contains_key("controllable"));
        // The int on top where the object is popped first: the object's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[O(c), I(0)]);
        assert!(r.is_err());
        assert!(!w.get(c).unwrap().state.contains_key("controllable"));
    }

    /// 0x00661038-0x0066103D `CMP [ESP+4],0; SETNZ CL`: any non-zero int (-1, 2) makes the creature controllable, 0 does not.
    #[test]
    fn setcontrollable_0x00660ff0_any_non_zero_int_is_controllable() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let hero = w.hero();
        for v in [-1, 2, 1] {
            call(&mut w, hero, SET_CONTROLLABLE, &[O(c), I(0)]);
            assert_eq!(w.get(c).unwrap().state["controllable"], 0);
            call(&mut w, hero, SET_CONTROLLABLE, &[O(c), I(v)]);
            assert_eq!(w.get(c).unwrap().state["controllable"], 1, "int {v}");
        }
    }

    /// 0x0066102F-0x00661036: GetCreatureById finds no creature for a placeable or OBJECT_INVALID; nothing is written and the
    /// command still succeeds.
    #[test]
    fn setcontrollable_0x00660ff0_no_creature_does_nothing_and_succeeds() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
        let (r, _) = set_controllable_on(&mut w, &[I(0), O(door)]);
        assert_eq!(r, Ok(()));
        assert!(!w.get(door).unwrap().state.contains_key("controllable"));
        let (r, _) = set_controllable_on(&mut w, &[I(1), O(OBJECT_INVALID)]);
        assert_eq!(r, Ok(()));
    }

    /// 0x00661043: made uncontrollable, the controlled creature is deselected and the first living controllable member of the
    /// active party is selected (0x006A5F40); made controllable, only the flag changes and the selection stays.
    #[test]
    fn setcontrollable_0x00660ff0_uncontrollable_hands_control_on_controllable_only_sets_the_flag() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        crate::game::party::selection::set_selection(&mut w, members[0], true);
        assert_eq!(crate::game::party::selection::controlled(&w), members[0]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(1)]);
        assert_eq!(selection(&w), vec![members[0]], "controllable: the selection stays");
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(0)]);
        assert_eq!(w.get(members[0]).unwrap().state["controllable"], 0);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x00661048 `XOR EAX,EAX`: once both values are popped the command answers 0 and pushes nothing, creature or not.
    #[test]
    fn setcontrollable_0x00660ff0_returns_success_and_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
        let (r, stack) = set_controllable_on(&mut w, &[I(1), O(c)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        let (r, stack) = set_controllable_on(&mut w, &[I(1), O(door)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// Runs SetPrimaryControlled on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_primary_controlled_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, SET_PRIMARY_CONTROLLED, 1);
        (r, m.stack().to_vec())
    }

    /// 0x0066105B-0x00661064: the object's pop failing (an empty stack, or an int where the object is) is 0xFFFFFD81, an
    /// error, and nothing is selected.
    #[test]
    fn setprimarycontrolled_0x00661050_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        let (r, _) = set_primary_controlled_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_primary_controlled_on(&mut w, &[I(members[0] as i32)]);
        assert!(r.is_err());
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x00661074-0x0066107D: with no party (GetParty answers 0) nothing is done: the flag is left and nobody is selected;
    /// the command still answers 0.
    #[test]
    fn setprimarycontrolled_0x00661050_does_nothing_with_no_party() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let m0 = members[0];
        let hero = w.hero();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(m0), I(0)]);
        let before = selection(&w);
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        let (r, _) = set_primary_controlled_on(&mut w, &[O(m0)]);
        assert_eq!(r, Ok(()));
        assert_eq!(w.get(m0).unwrap().state["controllable"], 0);
        assert_eq!(selection(&w), before);
    }

    /// 0x00661096 `ForScript_SetControllable(1)`: an uncontrollable creature is made controllable, a dead one too.
    #[test]
    fn setprimarycontrolled_0x00661050_makes_it_controllable_dead_or_alive() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        for &m0 in &members {
            call(&mut w, hero, SET_CONTROLLABLE, &[O(m0), I(0)]);
        }
        crate::test_support::set_health(&mut w, members[1], 0.0);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[0])]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[1])]);
        assert_eq!(w.get(members[0]).unwrap().state["controllable"], 1);
        assert_eq!(w.get(members[1]).unwrap().state["controllable"], 1);
    }

    /// 0x006610B8-0x006610C2 `SetSelection(id, 0, 1)`: a living creature becomes the selection alone and is controlled; its
    /// click argument is 0, so no Click is played.
    #[test]
    fn setprimarycontrolled_0x00661050_selects_a_living_creature_without_a_click() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, true);
        w.interface.sounds.clear();
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[1])]);
        assert_eq!(selection(&w), vec![members[1]]);
        assert_eq!(crate::game::party::selection::controlled(&w), members[1]);
        assert!(w.interface.sounds.is_empty(), "SetSelection's click argument is 0");
    }

    /// 0x006610B2-0x006610B6: a dead creature (slot 0x1D0 not 0) is not selected; whoever was controlled stays.
    #[test]
    fn setprimarycontrolled_0x00661050_a_dead_creature_is_not_selected() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[0])]);
        assert_eq!(selection(&w), vec![hero]);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x006610C8 `XOR EAX,EAX`: once the object is popped the command answers 0 and pushes nothing, selected or not.
    #[test]
    fn setprimarycontrolled_0x00661050_returns_success_and_pushes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let (r, stack) = set_primary_controlled_on(&mut w, &[O(members[0])]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        crate::test_support::set_health(&mut w, members[0], 0.0);
        let (r, stack) = set_primary_controlled_on(&mut w, &[O(members[0])]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }
}
