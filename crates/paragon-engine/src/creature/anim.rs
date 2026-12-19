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
//!
//! Track binding parity (#483, `ac3f5af6`): `ModelAnimation::BindTracks` (0x008164C0) binds by an ordered merge-join
//! of exact UTF-16 names (`wcscmp`) between the clip's channels and the model's `xprt` export slots. Audited across
//! the entire shipped install (`paragon-assets` `shipped_clips_and_model_exports_are_lowercase_and_sorted_for_bind_tracks`):
//! all 4,522 `.ani` clips have 0 uppercase and 0 out-of-order channel names (only 25 `fxa_*` VFX clips carry adjacent
//! duplicate emitter channel names), and all 7,673 `.mmh` models have 0 uppercase export names and 0 out-of-order
//! valid export slots (`controller_index != u32::MAX`). Lower-cased hash binding via [`target_of`] therefore binds
//! the exact same bone tracks as `BindTracks` on all shipped data.

mod cache;
mod clip;
mod graph;
pub(crate) mod sampling;
#[cfg(test)]
mod tests;

pub use cache::{ClipCache, ClipKey, Marks, figure_clip};
pub use clip::{REST_BASELINE_WEIGHT, bevy_clip, bevy_clip_scaled, rest_baseline_clip, target_of};
pub use graph::{
    ClipKinds, CreatureGraph, Layers, MovementGraph, MovementTreeGroups, MovementTreeNodes, creature_graph,
};
