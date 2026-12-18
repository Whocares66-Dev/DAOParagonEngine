//! A use of an ability's timing as plain data (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2;
//! dev/TURN_BASED.md, "A command's timed phases"): how long a cast's sub-action lasts over the creature's clips, the
//! impacts a cast raises, an aimed ability's shot and where a projectile flies to. The app (`paragon`,
//! scripting/abilities.rs) reads the creature's clips and trees, calls these, and plays the clips.

mod progress;
mod projectile;
pub mod use_ability;

#[cfg(test)]
mod tests;

pub use progress::{ActionBarSent, SubActionProgress};
pub(crate) use progress::{sub_action_begin, sub_action_end, sub_action_pending_done, wants_action_bar};
#[cfg(test)]
pub(crate) use projectile::FALLBACK_TARGET_HOOK;
pub(crate) use projectile::get_destination;

/// A node's length, in ms, where the creature's trees have none for a named animation row: 0x00A5F7A0 falls to
/// 0x00A5EE50, which asks the model (`GraphicsStructures::Object` slot 27, 0x00547210) by the row's AnimName with an
/// empty root tree's name, so each of its trees is asked (`ModelAnimationTree` 0x00813E60, which starts at -1.0 and
/// keeps it on a missing name); -1.0 s, times 1000 (0x00A5EEA0) (DAOLib 26f1d38, dev/ANIMATION.md "Its length"; the
/// trees are the Object's +0x180 array of ModelAnimationTree pointers, `Object::GetClipLength` 0x00547210 reading it at
/// 0x00547261, starting at -1.0 and stopping at the first answer other than -1.0). The arcane horror's Cast Area (247,
/// `c_rah.a_end` 2.267 s) runs on into Cast Area end (291), which its trees lack: 2267 - 1000 = 1267, so its casts last
/// 1014 ms, as vanilla's 1.05 to 1.15 s with the step's lag (#213).
#[cfg(test)]
pub(crate) use paragon_math::time::MISSING_NODE_MS;

/// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F), in seconds: `L - L * 20 / 100`
/// integer milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), `L` the cast row's
/// [`crate::animation::animation_step_length`].
pub fn cast_command_seconds(step_ms: i32) -> f32 {
    (step_ms - step_ms * 20 / 100) as f32 / 1000.0
}
