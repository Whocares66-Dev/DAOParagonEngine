//! The AI level: `CCCreature::UpdateAILevel`, `CCObject::SetAILevel` and `AIMaster`'s lists by level.

mod levels;
mod script;
mod updates;

#[cfg(test)]
pub(crate) mod tests;

pub use levels::{ai_level, updated};
pub(crate) use levels::{ccobject_set_ai_level, clear_ai_level, store_ai_level};
pub(crate) use script::for_script_set_ai_level;
pub use script::set_ai_level;
pub use updates::{chosen_ai_level, update_ai_level, update_all_ai_levels};
pub(crate) use updates::{request_ai_level_update, set_current};

/// `CSERVERAIMASTER_AI_LEVEL_*` of the chooser: very high for the controlled, normal for a party member.
pub(crate) const AI_CONTROLLED: i32 = 4;
pub(crate) const AI_MEMBER: i32 = 3;

/// The highest AI level a list exists for (`AIMaster::SetAILevel` 0x0064B400 takes 0..=4: `CMP EDI, 4; JA` at
/// 0x0064B40C).
const MAX_AI_LEVEL: i32 = 4;
