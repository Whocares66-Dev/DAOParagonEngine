//! `GUI::GUILevelUp`'s character-generation messages.

use crate::game_modes::chargen::CHARGEN_SPECIALIZATION;
use crate::game_modes::chargen::CHARGEN_START;
use crate::game_modes::game_mode_controller::module_event;

/// `GUI::GUILevelUp::HandleMessage_CharGenStartMessage` (0x00733D10): the level-up screen's start, CHARGEN_START
/// (`[event+0x20] = 0x2C` at 0x00733D8C) from the module to it, object 0 the message's creature (+4, 0x00733D77) and
/// int 0 its mode (+8, 0x00733D93), delivered at once (0x00733DB1); handled (`MOV AL,1` at 0x00733DB6). The module is
/// taken with no test (`GetModule` 0x005D4FC0 at 0x00733D3A, its +4 read at once), so the screen has no paperdoll step
/// and no OBJECT_INVALID case.
pub fn level_up_handle_message_char_gen_start_message(
    module: u32,
    creature: u32,
    mode: i32,
) -> crate::scripting::events::EventData {
    module_event(module, CHARGEN_START, vec![creature], vec![mode])
}

/// `GUI::GUILevelUp::HandleMessage_CharGenSelectLevelupClassMessage` (0x00733DD0): the level-up screen's
/// specialization, SELECT_LEVELUP_CLASS ([`CHARGEN_SPECIALIZATION`], `[event+0x20] = 0x34` at 0x00733E4C) from the
/// module to it, object 0 the message's creature (+4, 0x00733E37) and int 0 the class (+8, 0x00733E53), delivered at
/// once (0x00733E71); handled (`MOV AL,1` at 0x00733E76). The module is taken with no test, as the start's.
pub fn level_up_handle_message_char_gen_select_levelup_class_message(
    module: u32,
    creature: u32,
    class: i32,
) -> crate::scripting::events::EventData {
    module_event(module, CHARGEN_SPECIALIZATION, vec![creature], vec![class])
}
