use crate::game::party::membership::{ACTIVE, add_non_party_follower};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn set_follower_state_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetFollowerState (0x0065E6E0): only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58,
        // the JZs at 0x0065E767 and 0x0065E776: `get_party`); with none, nothing. Before the set it sends online
        // telemetry ('GAME', with 'FJON' for a state not 0 on a creature outside the pool or 'FLEV' for 0 on one in
        // it) for a creature whose tag is not "player" (the `!=` 0x004C0E50 at 0x0065E890) and is a row of the
        // module's party picker table (column 0x88578372, 0x0065E8F9), the tag from its ninth character as the
        // text. `ForScript_SendOnlineTelemetry` (0x0047D4D0 at 0x0065E96A) returns at once with no online service
        // and changes no game state (gui/functions.rs), so it is not kept.
        self.party_object_set_int(m, |this, o, state| {
            // CALL 0x0063B9A0 at 0x0065E9B4
            crate::game::party::membership::script_backend_set_follower_state(&mut this.game, o, state);
        })
    }

    pub(crate) fn add_to_party(&mut self, m: &mut Machine) -> Result<(), String> {
        // AddToParty (oCreatureToAdd, oPlayer), registered by the exe and commented out of
        // script.ldf; its second object is popped and never used. SetFollowerState(o,
        // ACTIVE) (0x0065E560, DAOLib dev/PARTY.md), only where the client has a party
        // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5A3 and 0x0065E5AA:
        // `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E56D
        m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E58C
        if self.has_party() {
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
        if self.has_party() {
            // CALL 0x0063B9A0 at 0x0065E602
            crate::game::party::membership::script_backend_set_follower_state(&mut self.game, o, 0);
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
        self.party_object_int(m, |this, o| i32::from(add_non_party_follower(&mut this.game, o)))
    }

    // RemoveNonPartyFollower 0x006613E0: handler (DAOLib dev/script_commands)
    pub(crate) fn remove_non_party_follower(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveNonPartyFollower (0x00631E00, membership.rs), only where the client has a party (`GetParty` 0x005D57C0
        // at 0x0066140B, the JZ at 0x00661412: `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006613F3
        if self.has_party() {
            // CALL 0x00631E00 at 0x0066141A
            crate::game::party::membership::for_script_remove_non_party_follower(self.game.world, o);
        }
        Ok(())
    }
}
