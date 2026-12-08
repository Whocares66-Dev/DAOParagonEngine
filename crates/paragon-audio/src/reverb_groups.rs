//! `CContentRenderer_FMOD`'s reverb groups: the presets, their fades and an event's send.

mod groups;
mod send;

#[cfg(test)]
mod groups_tests;
#[cfg(test)]
mod send_tests;

pub use groups::{REVERB_GROUPS, ReverbApply, ReverbGroups, ReverbSet};
pub use send::{ReverbSend, blend, blend_int, reverb_dry, reverb_send};
