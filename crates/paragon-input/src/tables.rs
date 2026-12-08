//! The engine's input registrations as data (#352), in the exe's order, transcribed from the GOG exe by two readers
//! independently (a stack emulator over the disassembly, with hand checks); their tables agree on every value.
//! A script wrote the registration data from that transcription. Edit the transcription to change the data.
//! DAOLib dev/INPUT.md describes the machinery these tables fill.
//!
//! - [`NumberedInput`]: `Input::RegisterInputNames` (0x00895F10), the 76 numbered inputs.
//! - [`GROUP_RULES`]: `Input::RegisterInputMessages` (0x006DC900), each group's allowed and barred inputs and message
//!   texts and its flags, the array helpers 0x006DC880 (a text) and 0x006DC8C0 (an input) spread to each group named.
//! - [`Action`] and [`REGISTRATIONS`]: `Input::RegisterActions` (0x006E30D0).
//! - [`DEFAULT_KEYS`]: the defaults 0x006E9510, which `Input::ResetKeys` (0x006EA9F0) runs.
//!
//! A transcription kept whole: not every input, action or key has a reader in Paragon yet.

mod actions;
mod defaults;
mod group_rules;
mod groups;
mod ini;
mod key_names;
mod numbered;
mod registrations;

pub use actions::Action;
pub use defaults::DEFAULT_KEYS;
pub use group_rules::{GROUP_RULES, Rule};
pub use groups::Group;
pub use ini::{INI_SECTION, UNASSIGNED, ini_text, ini_value, parse, write_ini_value};
pub use key_names::{
    ALT_PREFIX_TEXT, CTRL_PREFIX_TEXT, INPUT_MAPPINGS_COLUMN, INPUT_MAPPINGS_TABLE, KEY_NAMES, KeyRecords,
    SHIFT_PREFIX_TEXT, UNKNOWN_KEY_TEXT, UNREGISTERED_NAME, key_name, key_named, key_rows,
};
pub use numbered::NumberedInput;
pub use registrations::{REGISTRATIONS, Registration, Trigger};
