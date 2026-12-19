//! The explore mode's script-requested targeting and the party's auto level-up on entering it (read 2026-11-06 in the
//! GOG exe):
//!
//! - **`RequestTarget`** (`ScriptCommand::REQUESTTARGET` 0x00664840) pops, in this order, an int `A`, two floats `B`
//!   and `C`, an int `D`, an object `E` and, with more than four arguments, a string, and asks the mode of the game
//!   (explore 0 or combat 1; any other mode nothing) to `BeginScriptTargeting` (0x0070BB70). That keeps `A` (+0x54, the
//!   target-type mask the aim is judged by in place of an ability's), `D` (+0x5C, the event number), the calling object
//!   (+0x60), `E` (+0x64, the event's recipient) and the string (+0x68); the aim's size is `B` (0x00C35F78) and its
//!   length 0, a circle where `B` is not 0. `C` is not used. [`ScriptTarget`] is that record and
//!   [`CursorTarget::request_target`](crate::input::aim::CursorTarget::request_target) the command's side of it.
//! - **`DeliverTargetEvent`** (0x0070D8D0): when the player picks, the aim ends with an event of number `D` made by the
//!   controlled creature, object 0 the target (or none), vector 0 the point, the string (where it has one) its own
//!   script, delivered at once (`AIMaster::DeliverNow(caller, E, 10, event)`): [`ScriptTarget::build_target_event`].
//! - **`AutoLevelUpParty`** (0x0070D760): `GameModeExplore::Enter` (0x0070E820, 0x0070E966; not the combat mode's,
//!   whose +0x5C is 1) sends each party member that can level up and has auto level-up on (`GetAutoLevelUp` not 0) an
//!   `AutoLevelUpMessage` to the level-up scene, whose handler (`GUICharGenBase` 0x007FCF60) raises the chargen event
//!   56 ([`auto_level_up_next`]).
//!
//! The string goes to the event's own script, the wstring at +0x2C (0x0070D959-0x0070D966: where the string's length,
//! +0x7C, is not 0, `LEA ECX,[ESI+0x2C]`), which delivery runs in place of the receiver's own (DAOLib
//! dev/script_commands/events.md), not string 0 of the data arrays; the calling object (+0x60) is `DeliverNow`'s sender
//! (0x0070D97A, the argument pushed first), which the script event does not carry.

mod ability;
mod area;
mod auto_level;
mod cursor;
mod script;
mod state;

pub use ability::{
    AOE_TYPE_CIRCLE, AOE_TYPE_CONE, AimShape, Order, PerformAbility, TARGET_AREA_OF_EFFECT, TARGET_BODY,
    TARGET_FRIENDLY, TARGET_HOSTILE, TARGET_PARTY_HOSTILE, TARGET_PLACEABLE, TARGET_SELF, USE_TYPE_MODE,
    ability_target_shape, handle_message_perform_ability_message, handle_message_perform_ability_message_gui,
    on_caster, order_off_caster, perform_ability_handled_in, valid_target,
};
pub use area::{AIM_QUERY_MARGIN, AimPlacement, AimedArea, mark_aimed_area, update_aim};
pub use auto_level::auto_level_up_next;
pub use cursor::{
    CursorPick, Pointed, aim_cursor_name, aim_good, aim_record_valid, perform_ability_on_player_message,
    perform_ability_on_target_under_cursor_message,
};
pub use script::ScriptTarget;
pub use state::{CancelledAim, check_targeting, end_targeting, handle_message_cancel_ability_targeting_message};

#[cfg(test)]
mod test_support;
