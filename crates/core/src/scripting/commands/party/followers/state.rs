use crate::game::party::follower_info::{
    for_script_get_follow_party_leader, for_script_get_follower_sub_state, for_script_is_follower_locked,
    for_script_set_follow_party_leader, for_script_set_follower_locked, for_script_set_follower_sub_state,
};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    // GetFollowPartyLeader 0x0065EBC0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_follow_party_leader(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetFollowPartyLeader (0x00632A80, Party.md): the follower map's entry +9; TRUE
        // for a creature with no entry (the backend's default). #34: a new entry is made
        // with it 1 (0x0063A0D5, DAOLib dev/PARTY.md), whoever the creature is. The handler asks only where the client
        // has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EBF8 and 0x0065EBFF: `get_party`); with
        // none, 0 is pushed (`XOR ESI,ESI` at 0x0065EBD5), not the backend's TRUE.
        self.party_object_int(m, |this, o| {
            i32::from(for_script_get_follow_party_leader(this.game.world, o))
        })
    }

    // SetFollowPartyLeader 0x0065EC30: handler (DAOLib dev/script_commands)
    pub(crate) fn set_follow_party_leader(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetFollowPartyLeader (0x00632A20, Party.md): non-zero is 1, written to the
        // follower map's entry, none given to a creature without one. Following itself is
        // the host's to play. The handler writes only where the client has a party (`g_clientExoApp`+0xD0 then its
        // +0x58, the JZs at 0x0065EC83 and 0x0065EC8A: `get_party`); with none, nothing.
        self.party_object_set_int(m, |this, o, v| {
            for_script_set_follow_party_leader(this.game.world, o, v != 0);
        })
    }

    /// GetFollowerSubState (`ScriptCommand::GETFOLLOWERSUBSTATE` 0x0065E9E0 over
    /// `ScriptBackend::ForScript_GetFollowerSubState` 0x006328E0, Party.md): the object popped (CALL 0x00A2F6D0 at
    /// 0x0065E9F7); the follower map's entry +4, 0 for a creature with no entry (not in the pool, or not a creature
    /// at all). Asked only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EA18
    /// and 0x0065EA1F: `get_party`); with none, 0 is pushed (`XOR ESI,ESI` at 0x0065E9F5).
    pub(crate) fn get_follower_sub_state(&mut self, m: &mut Machine) -> Result<(), String> {
        self.party_object_int(m, |this, o| for_script_get_follower_sub_state(this.game.world, o))
    }

    /// SetFollowerSubState (`ScriptCommand::SETFOLLOWERSUBSTATE` 0x0065EA50 over
    /// `ScriptBackend::ForScript_SetFollowerSubState` 0x00632880, Party.md): the object and the int popped (CALLs at
    /// 0x0065EA6E and 0x0065EA8C); any int, as given, written to the follower map's entry, with no event; a creature
    /// with no entry is given none. Written only where the client has a party (the JZs at 0x0065EAA3 and 0x0065EAAA:
    /// `get_party`); with none, nothing.
    pub(crate) fn set_follower_sub_state(&mut self, m: &mut Machine) -> Result<(), String> {
        self.party_object_set_int(m, |this, o, v| for_script_set_follower_sub_state(this.game.world, o, v))
    }

    /// IsFollowerLocked (`ScriptCommand::ISFOLLOWERLOCKED` 0x0065EAD0 over `ScriptBackend::ForScript_IsFollowerLocked`
    /// 0x006329B0, Party.md): the object popped (CALL 0x00A2F6D0 at 0x0065EAE7); the follower map's entry +8, 0 for a
    /// creature with no entry. Asked only where the client has a party (the JZs at 0x0065EB08 and 0x0065EB0F:
    /// `get_party`); with none, 0 is pushed (`XOR ESI,ESI` at 0x0065EAE5).
    pub(crate) fn is_follower_locked(&mut self, m: &mut Machine) -> Result<(), String> {
        self.party_object_int(m, |this, o| {
            i32::from(for_script_is_follower_locked(this.game.world, o))
        })
    }

    /// SetFollowerLocked (`ScriptCommand::SETFOLLOWERLOCKED` 0x0065EB40 over
    /// `ScriptBackend::ForScript_SetFollowerLocked` 0x00632950, Party.md): the object and the int popped (CALLs at
    /// 0x0065EB5E and 0x0065EB7C); whether the int is not 0 written to the follower map's entry, with no event; a
    /// creature with no entry is given none. A locked follower's state is not to be changed by the player through the
    /// interface (its doc comment); scripts may still change it. Written only where the client has a party (the JZs
    /// at 0x0065EB93 and 0x0065EB9A: `get_party`); with none, nothing.
    pub(crate) fn set_follower_locked(&mut self, m: &mut Machine) -> Result<(), String> {
        self.party_object_set_int(m, |this, o, v| {
            for_script_set_follower_locked(this.game.world, o, v != 0);
        })
    }
}
