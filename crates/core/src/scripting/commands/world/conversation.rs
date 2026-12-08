//! The conversation script commands' handlers (BeginConversation, GetPCSpeaker, the ambient dialogs), each a slot of
//! the exe's `CVirtualMachineCommands` table.

use crate::conversation::asking;
use crate::game::party::selection;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    // DialogIsAmbient (0x0065DC00): the client app's +0x214, which the conversation's last action or condition set.
    pub(crate) fn dialog_is_ambient(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.conversation_state().globals.ambient.into()));
        Ok(())
    }

    // GetConversationEntryParameter (0x0065DBD0): the client app's +0x210, the last action's or condition's
    // ScriptParameter.
    pub(crate) fn get_conversation_entry_parameter(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.conversation_state().globals.parameter));
        Ok(())
    }

    // GetPCSpeaker (0x00661870, DAOLib dev/script_commands/dialog.md): the creature the
    // player controls, whatever conversation runs or none; no conversation state is read,
    // so a controlled follower is answered rather than the hero. Only in a script run on a
    // valid object (the command object's +0x4, `CMP [ECX + 0x4], 1` at 0x00661873, RunScript
    // 0x00A31E70's fourth argument): one run with none, as Deprecated_ExecuteScript of a target
    // not found (0x00653E99) and a cutscene's end script (0x006925DC) are, OBJECT_SELF invalid
    // in Paragon, answers OBJECT_INVALID (the -1 at 0x00661870).
    pub(crate) fn get_pc_speaker(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Object(if m.self_valid() {
            selection::controlled(self.game.world.party_state())
        } else {
            OBJECT_INVALID
        }));
        Ok(())
    }

    // HasConversation (0x0065DB60, DAOLib dev/script_commands/dialog.md): `GetObjectById` (0x005D5BE0, the call at
    // 0x0065DB95: an object not there, an area, the module or the party answers 0), then `CResRef::IsNotEmpty`
    // (0x00A29F60) of its dialog (+0x3D8, 0x0065DB9E).
    pub(crate) fn has_conversation(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let set = self.game.world.object(o).is_some_and(|o| o.dialog.is_set());
        m.push(Value::Int(set.into()));
        Ok(())
    }

    // BeginConversation 0x0065D9A0: handler (DAOLib dev/script_commands)
    pub(crate) fn begin_conversation(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // BeginConversation(oInitiator, oTarget, rDialogFile): the name cut at its first '.', the initiator the
        // controlled creature where it is the target; a target missing, inactive or dead asks nothing and answers 0
        // (`crate::conversation::asking::begin_conversation_initiator`). Else asked of the host, which plays the
        // target's conversation (or the one named) as the mode's request (dialogue.rs), and 1; 0 where it does not open
        // (`Conversation::Open` 0x007EF310: no name, no resource, or no conversation header).
        let (initiator, target, file) = if args >= 1 {
            (m.pop_object()?, m.pop_object()?, m.stack_pop_resource()?.to_string()) // StackPopResource, 0x0065DA3E
        } else {
            (OBJECT_INVALID, OBJECT_INVALID, String::new())
        };
        let file = asking::conversation_name(&file).to_owned();
        self.game
            .print(format!("BeginConversation {initiator} {target} {file:?}"));
        // CCObject::BeginConversation (0x006976B0): the name given or the object's own; `GameModeDialogData::Create`
        // (0x0068CEE0) opens it, 0x00697750 `test eax, eax; jz` -> 0x00697790 `xor al, al` where it does not open,
        // else `SetGameMode(4, 1, data)` (0x00697765) and 0x0069777B `mov al, 1`.
        let asked = asking::begin_conversation_initiator(self.game.world, initiator, target).and_then(|i| {
            let name = asking::conversation_to_open(self.game.world, target, &file);
            self.game.tables().conversation_opens(&name).then_some((i, name))
        });
        let answer = asked.is_some();
        if let Some((initiator, name)) = asked {
            // `SetGameMode(4, 1, data)` (0x00697765): the request filed in the call, `Create(target, initiator, name,
            // 0)` (0x0068CEE0) making the initiator the conversation's other party (+0x2C).
            let tag = self.game.world.get(target).map_or_default(|o| o.tag.clone());
            self.game.world.ask_conversation(crate::gui::ConversationRequest {
                owner: target,
                other: initiator,
                tag,
                file: name,
                forced: false,
            });
        }
        m.push(Value::Int(answer.into()));
        Ok(())
    }

    // ClearAmbientDialogs 0x006510F0: handler (DAOLib dev/script_commands)
    pub(crate) fn clear_ambient_dialogs(&mut self, m: &mut Machine) -> Result<(), String> {
        // `ScriptCommand::CLEARAMBIENTDIALOGS` (0x006510F0): the manager's `Clear(id, id == -1, 1)` (after the pop's
        // success test at 0x00651115, call at 0x00651129), its barks the host's (`BarkClears`), then 1.
        let id = m.pop_object()?;
        self.game
            .world
            .bark_clears_mut()
            .0
            .push(crate::conversation::ambient::BarkClear::script(id));
        m.push(Value::Int(1));
        Ok(())
    }
}
