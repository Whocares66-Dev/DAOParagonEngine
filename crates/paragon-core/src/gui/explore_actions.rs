//! What a click, or the default and secondary action keys, does to a target in the explore mode, as `GameModeExplore`
//! has it (read 2026-11-06 in the GOG exe, over DAOLib dev/GUI.md "What the click does by target"):
//!
//! - **The kind** of action an object offers: `GetPrimaryActionKind` (0x0070CAD0) and `GetSecondaryActionKind`
//!   (0x0070CC50), by the object's type byte (+0x14): 6 a creature, 7 an item (kind 7, which nothing carries out), 10 a
//!   placeable; [`get_primary_action_kind`] and [`get_secondary_action_kind`].
//! - **Carrying it out**: `PerformActionOnTarget` (0x00712830), by the kind: 3 talks, 4 attacks, 5 selects, 6
//!   deselects, 8 uses; [`perform_action_on_target`]. Its callers are the primary click under the cursor (0x007132B0),
//!   the secondary one (0x00713300), the default and secondary action messages on the selected target
//!   (`g_selectedTarget`; 0x00713350, 0x00713390), and `SelectHostileUnderCursor` (0x00712DE0,
//!   [`select_hostile_under_cursor`]).
//! - **A use by message** (`PerformUseObjectMessage` 0x0070BC60): `Orders::UseObject(user, object, action)` as sent, no
//!   kind, no checks ([`perform_use_object`]).
//!
//! The host answers what the world cannot: whether a creature has a conversation (its +0x860, the app's dialogue marks)
//! and the game data a placeable's action is read through.
//!
//! The fields the kinds read (2026-11-06): a creature's +0x4E8 is its cached IsHostile ([`is_hostile`]); a placeable's
//! +0x42C is SetObjectInteractive's byte (`0069ba79 MOV byte ptr [ESI+0x42c],AL`, [`interactive`](crate::world::interact::interactive)); the combat word
//! +0xC60\[0\] is GetCombatState's (`0065de0e MOV EDX,[EAX+0xc60] / MOV ESI,[EDX]`, the combat record's state); a
//! creature's +0x7F0 is its stealth mode (`Concealment::stealth_mode`), tested by the primary kind alone; a placeable's
//! +0x2C4 is its Plot byte (`placeable_action`). `PerformActionOnTarget` also sends the online telemetry of a talk
//! (`SendOnlineTelemetry`, 0x00712AB6, after the party picker name match) and calls the explore camera controller's
//! slot 0x28 with the member and the target's position after a talk (0x00712B04..0x00712B42) and after a use
//! (0x00712D09..0x00712D0F). None is ported, each with a `left` row of dev/ledger_notes.csv: the telemetry returns
//! unless an online session is signed in, and the slot is `Stub::NoOp_8` 0x00738C90, a bare `ret 8`, in
//! `CameraControllerExplore`'s table and in `CameraControllerBase`'s (DAOLib dev/CAMERA.md, "After a talk or a use").
//! The camera does nothing after either.

mod ability;
mod cursor;
mod kinds;
mod orders;

#[cfg(test)]
mod explore_mode_tests;
#[cfg(test)]
mod tests;

pub use ability::{AbilityOrder, game_mode_explore_use_ability, use_ability};
pub(crate) use cursor::creature_cursor_name;
pub use cursor::{
    CURSOR_ATTACK, CURSOR_CHEST, CURSOR_CONVERSE, CURSOR_EXAMINE, CURSOR_INVALID, CURSOR_STANDARD,
    get_object_cursor_name,
};
pub use kinds::{
    KIND_ATTACK, KIND_DESELECT, KIND_INVALID, KIND_ITEM, KIND_NONE, KIND_SELECT, KIND_TALK, KIND_USE,
    get_primary_action_kind, is_hostile,
};
pub(crate) use kinds::{get_secondary_action_kind, hostile_target_of_creature};
#[cfg(test)]
pub(crate) use orders::ORDER_RECEIVED;
pub(crate) use orders::attack_order;
pub use orders::{
    order_received, perform_action_on_target, perform_primary_action, perform_secondary_action, perform_use_object,
    select_hostile_under_cursor,
};

use crate::world::game::Data;

/// What the host knows of a creature that the world does not.
pub trait ActionHost {
    /// The game data, for the effects' base flags and a placeable's action.
    fn data(&self) -> Option<&dyn Data>;

    /// Whether the creature has a conversation to start (`+0x860`, the byte the click's talk tests).
    fn has_conversation(&self, creature: u32) -> bool;
}
