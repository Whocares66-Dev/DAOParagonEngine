//! The script commands' handlers that name the party's members (GetHero, GetPartyLeader, IsFollower, GetPartyList,
//! GetPartyPoolList), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECTS;
use crate::scripting::value::{OBJECT_INVALID, Value};

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    // GetHero 0x00660AA0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_hero(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Object(self.game.world.hero()));
        Ok(())
    }

    // #34: GetPartyLeader: the leader (+0x1E8), apart from control (party.rs).
    // GetPartyLeader 0x0066AC20: the client party's leader attribute (+0x1E8, 0x0066AC33) where there is a party
    // (`CClientExoApp::GetParty` 0x005D57C0, the JZ at 0x0066AC31: `get_party`), else OBJECT_INVALID (`OR ESI,-1` at
    // 0x0066AC27).
    pub(crate) fn get_party_leader(&self, m: &mut Machine) -> Result<(), String> {
        let leader = match membership::get_party(self.game.world) {
            Some(_) => membership::leader(self.game.world.party_state()),
            None => OBJECT_INVALID,
        };
        m.push(Value::Object(leader)); // CALL 0x00A2D980 at 0x0066AC47
        Ok(())
    }

    pub(crate) fn is_hero(&self, m: &mut Machine) -> Result<(), String> {
        // IsHero (0x00660A20, DAOLib dev/script_commands/players.md): the creature's CharType is 1.
        let o = m.pop_object()?;
        m.push(Value::Int(self.game.world.is_hero(o).into()));
        Ok(())
    }

    // IsFollower 0x00660CF0: handler (DAOLib dev/script_commands)
    pub(crate) fn is_follower(&self, m: &mut Machine) -> Result<(), String> {
        // A member of the player's party, the hero too (core_h's IsPartyMember is this):
        // party.rs. Asked only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at
        // 0x00660D20 and 0x00660D27); with none, 0 is pushed (`XOR ESI,ESI` at 0x00660CFD).
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00660CFF
        // CALL 0x00631830 at 0x00660D2E
        let v = membership::get_party(self.game.world).is_some() && membership::in_party(self.game.world, o);
        m.push(Value::Int(v.into())); // CALL 0x00A2D650 at 0x00660D3C
        Ok(())
    }

    // GetFollowerState 0x0065E670 (ForScript_GetFollowerState 0x00632810: the party's follower map's entry, 0 for none)
    pub(crate) fn get_follower_state(&self, m: &mut Machine) -> Result<(), String> {
        // As SetFollowerState set it; FOLLOWER_STATE_INVALID until then, but for the hero,
        // FOLLOWER_STATE_ACTIVE (1): read, the hero's making calls SetFollowerState(hero, 1) (`RestoreState`
        // 0x006A8AC0 after `CreateHero` 0x0069D910's template load; an import's `CreateHeroFromChargen` 0x0069DF10 at
        // 0x0069E015, its one caller 0x006D19E4; DAOLib dev/PARTY.md:581 and :645). sys_rewards_h's
        // RewardXP gives XP only to a creature whose state is not INVALID ("is party member"), and
        // the hero gets its XP in the game. The handler asks only where the client has a party
        // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E6A8 and 0x0065E6AF: `get_party`); with none,
        // 0 is pushed (`XOR ESI,ESI` at 0x0065E685).
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E687
        let v = if membership::get_party(self.game.world).is_some() {
            membership::follower_state(self.game.world, o) // CALL 0x00632810 at 0x0065E6B6
        } else {
            0
        };
        m.push(Value::Int(v)); // CALL 0x00A2D650 at 0x0065E6C4
        Ok(())
    }

    pub(crate) fn get_party(&self, m: &mut Machine) -> Result<(), String> {
        // GetParty (0x00651610) is a stub: it pops its argument and pushes OBJECT_INVALID, whatever it is given
        // (DAOLib dev/script_commands/plotman.md; `GetPartyLeader` and `GetPartyPoolList` are the working ones).
        m.pop_object()?;
        m.push(Value::Object(OBJECT_INVALID));
        Ok(())
    }

    pub(crate) fn get_party_list(&self, m: &mut Machine) -> Result<(), String> {
        // GetPartyList (COMMAND_GETPARTYLIST 0x00672BA0): the party object's member vector (+0x234), whichever
        // object is asked about; empty with no party. The player's party (party.rs). The vector is copied (0x00672C24)
        // only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00672C11 and
        // 0x00672C18: `get_party`); else the empty vector made at 0x00672BF6 is pushed as an object array (0x00672C5E).
        m.pop_object()?; // CALL 0x00A2F6D0 at 0x00672BCF
        let party = match membership::get_party(self.game.world) {
            Some(_) => membership::members(self.game.world)
                .into_iter()
                .map(Value::Object)
                .collect(),
            None => Vec::new(),
        };
        m.push(Value::array(OBJECTS, party));
        Ok(())
    }

    // GETPARTYSIZE (398, not in script.ldf; 0x0065E610 over ForScript_GETPARTYSIZE 0x0062F9D0): the object popped and
    // ignored, the length of the party's member list (the one GetPartyList copies); 0 with no party.
    pub(crate) fn get_party_size(&self, m: &mut Machine) -> Result<(), String> {
        m.pop_object()?;
        m.push(Value::Int(membership::members(self.game.world).len() as i32));
        Ok(())
    }

    // GetPartyPoolList: the party and every follower in its pool (party.rs). GetPartyPoolList 0x00672AC0: nothing
    // popped; the party's pool vector (+0x244, copied at 0x00672B1C) where the client has a party
    // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00672B03 and 0x00672B0A: `get_party`), else the empty vector
    // made at 0x00672AE9; pushed as an object array (0x00672B3F).
    pub(crate) fn get_party_pool_list(&self, m: &mut Machine) -> Result<(), String> {
        let pool = match membership::get_party(self.game.world) {
            Some(_) => membership::pool(self.game.world)
                .into_iter()
                .map(Value::Object)
                .collect(),
            None => Vec::new(),
        };
        m.push(Value::array(OBJECTS, pool));
        Ok(())
    }
}
