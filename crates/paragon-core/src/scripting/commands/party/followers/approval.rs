use crate::game::party::approval::{
    for_script_get_follower_approval, for_script_set_follower_approval_description,
    for_script_set_follower_approval_enabled, modify_follower_approval, queue_approval_notice,
};
use crate::game::party::membership::in_pool;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_bool;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    // GetFollowerApproval 0x00661190 (ForScript_GetFollowerApproval 0x006341C0: the approval record of that follower id
    // in the party's list, its approval attribute; 0 for none)
    pub(crate) fn get_follower_approval(&mut self, m: &mut Machine) -> Result<(), String> {
        // Asked only where the client has a party (`GetParty` 0x005D57C0 at 0x006611B3, the JZ at 0x006611BE:
        // `get_party`); with none, the 0 set at 0x006611BA is pushed.
        self.party_object_int(m, |this, o| for_script_get_follower_approval(this.game.world, o))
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
        let notify = opt_bool(m, args, 3, false)?; // CALL 0x00A2F3C0 at 0x0066111F
        if !self.has_party() {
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
        self.party_object_set_int(m, |this, o, v| {
            for_script_set_follower_approval_enabled(this.game.world, o, v != 0);
        })
    }

    // SetFollowerApprovalDescription 0x00661250 (ForScript_SetFollowerApprovalDescription 0x00631290: the record of
    // that follower id gets the description; none, nothing)
    pub(crate) fn set_follower_approval_description(&mut self, m: &mut Machine) -> Result<(), String> {
        // Only where the client has a party (`GetParty` 0x005D57C0 at 0x006612BA, the JZ at 0x006612C3: `get_party`);
        // with none, nothing. The int is the LocString's string reference (0x004D1C70 at 0x006612CE).
        self.party_object_set_int(m, |this, o, strref| {
            for_script_set_follower_approval_description(this.game.world, o, strref as u32);
        })
    }
}
