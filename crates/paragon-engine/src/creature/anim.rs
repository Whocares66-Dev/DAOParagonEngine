//! The game's animation clips (`.ani`, lib-agent's clip::ClipOf, DAOLib #157) as
//! Bevy's: each channel a curve on the node it names (matched without case: the
//! clips name "root", the models "Root"), rotations on the node's rotation and
//! translations on its translation.
//!
//! A translation key is a delta: the node goes to its rest translation plus the key (lib-agent,
//! 2026-10-17, exact to four decimals at three nodes of mov.walkf against hm_arm_hvya_0, the
//! clip's god_rotation replacing the model's turned GOD as any rotation channel replaces its
//! node's rotation). A rotation key is the node's rotation outright.
//!
//! A figure's animation scale (apr_base's ModelScaleX/Y/Z) multiplies that delta, axis by axis, unless the clip's file
//! says to ignore it (core's `animation::character::clip_translation_scale`, from `CollectActiveClips` 0x008149D0 and
//! `SampleVector3Track` 0x00811A60): [`bevy_clip_scaled`]. Nothing else of the figure is scaled by it.
//!
//! Root motion: a clip's channels are bound to the model's nodes by name and played as they are, the root's
//! with them (`ModelAnimation::BindTracks` 0x008164C0, read for #353): nothing of its travel is taken out. A
//! walk or run loop's root does not travel (the creature is moved at apr_base's Game_*Speed, the loop played
//! at speed / Anim_*Speed); a start, stop or turn moves the creature by its `.gad`'s gob channels (#353).

mod cache;
mod clip;
mod graph;
#[cfg(test)]
mod tests;

pub use cache::{ClipCache, ClipKey, Marks, figure_clip, figure_clip_in};
pub use clip::{REST_BASELINE_WEIGHT, bevy_clip, bevy_clip_scaled, rest_baseline_clip, target_of};
pub use graph::{ClipKinds, CreatureGraph, Layers, creature_graph};
