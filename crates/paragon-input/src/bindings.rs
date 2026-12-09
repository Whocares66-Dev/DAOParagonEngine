//! Keys to the game's inputs and messages (DAOLib dev/INPUT.md, "Bindings", "Actions and their keys",
//! "`KeyBindings.ini` and the defaults"; the tables are tables.rs's):
//!
//! - **The actions' keys** ([`ActionKeys`]) as `ResetKeys` (0x006EA9F0) and `LoadKeyBindings` (0x00895580) make them:
//!   every key cleared, the defaults (0x006E9510), `keymap.gda` (table 292, the language's column or `EN-US`, its
//!   `TeleportPlayer--DEBUG` skipped), then the player's `KeyBindings.ini`, each of whose keys is taken from whatever
//!   action held it (`TakeKey` 0x00893BA0).
//! - **Remapping a key** ([`Remapping`], the Options screen's Controls tab): `EnableKeyRemappingMessage` (0x008947F0)
//!   names the action and slot waiting for a key; the frame's next raw input (`HandleRawInput` 0x00894ED0) goes to
//!   `SetKey` (0x00894CC0) with its report, which refuses a key the action's mappings do not take (`IsKeyValid`
//!   0x00893840), takes it from the action that held it and says so in `RemappingError`; the Options screen's OK writes
//!   the slots changed (`SaveToConfig` 0x00895980).
//! - **A key's messages** ([`Mapper`]): an action's message mappings under its two keys, and the fixed ones, looked up
//!   by the event's word with the modifiers held (the mapper's map +0x14) and, for an entry keyed without them, by the
//!   word without (+0x38); each message text is sent only if the groups on let it through (0x0087C950).
//! - **A numbered input's bindings** ([`Bindings`]): the fixed ones (a modifier-free one under every combination of
//!   Shift, Ctrl and Alt) and an action's input mappings under its keys. `IsDown` (0x00892340) is any of them down,
//!   a chord's both keys, and only if the groups let the input through.
//! - **A key down** (the state query, 0x0087E080, 0x0087E0E0): a keyboard key only with exactly its modifiers held (a
//!   word of modifiers alone answers whether exactly those are held); a mouse button likewise, with the first two
//!   swapped under `SwapMouseButtons` (`QueryMouseState` 0x0087E0E0, the option at `ClientOptions` +0x350).
//! - **`AxisPair`** (0x00892670): a numbered input's first binding's two keys as ints ([`Frame::pairs`]).
//!
//! The app reads the devices ([`Pressed`]), the install's keymap and the player's ini, and sends the messages.

mod action_keys;
mod devices;
mod event;
mod mapper;
mod message;
mod numbered;
mod raw;
mod remapping;

pub use action_keys::{ActionKeys, CustomActionSpec, KEY_CLEARED_TEXT, KEY_REMAPPED_TEXT, MOD_ACTION_PREFIX, Report};
pub use devices::{Answer, Devices, NO_CURSOR_POINT, Pressed, held_cursor_point, swapped_mouse_code};
pub use event::{Event, is_key_valid, merge_event};
pub use mapper::{Dispatched, Mapper};
pub use message::KeyMessage;
pub use numbered::{Bindings, Frame, bind_pair_with_modifier_variants, bind_with_modifier_variants};
pub use raw::{
    MODIFIER_SCANCODES, RawInput, Record, WHEEL_DELTA, emit_key_releases, modifier_change_events, wheel_record_notches,
};
pub use remapping::{RemapMessage, Remapping};

#[cfg(test)]
mod tests;
