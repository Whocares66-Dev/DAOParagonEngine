//! A clip's root motion (#353): while a start, stop or turn clip plays with root motion, its `.gad`'s gob channels
//! place and turn the creature, not the movement controller (DAOLib #287 reads the file; dev/ANIMATION.md, the reading
//! of #351; paragon-agent-2's reading of the controller, movement/walk.rs).
//!
//! `ApplyRootMotion` (0x006A3150) puts the creature at its start place plus the clip's gob translation at the clip's
//! time, turned by the facing it started with and scaled (absolute, not a step), and its facing at the start's plus the
//! gob's turn, scaled. The clip's time runs at its play rate (dt x RootMotion +0x30 x +0x6C; a turn's rate is min(1.3,
//! length x 120 / angle)). It ends at the `.gad`'s own length (4009), or when the clip is stopped or its tree removed
//! (StopAnimation 0x00A606B0, 0x00A606E3). While it holds, the controller's facing change this frame turns the clip's
//! base (RootMotion +0x10/+0x20 through 0x00A65E60), but only for a clip with no turn of its own (0x006BBA83): in a
//! turn, or a start of 90 or 180 degrees, the clip's rotation is the turn (DAOLib dev/ANIMATION.md, d517ac9).
//!
//! A sync or effect victim's clip with a gob track moves it too (the knockdown's fall and get-up, a death): the clip's
//! placement (`ApplyAnimationPlacement` 0x007A3370, from `PlayClipTimed` 0x007A4D50) gives the root motion a target
//! place and yaw that `RootMotion::Update` (0x00A65ED0) lerps to over [`paragon_core::game::sync::end_ms`], and the
//! result goes through the movement controller's step (`ApplyRootMotion`'s vtable 0x11c,
//! `movement::walk::controller_move`), so walls stop it.
//!
//! The record is the creature's in core (`CreatureData::root_motion`, one a creature, never replaced): the movement
//! controller (movement/walk.rs) plays its clips into it with the scales it chooses from the clip's [`totals`] and
//! writes no position while it runs, and takes the creature back once it holds nothing (at the clip's end, or a reset).
//!
//! The rule is core's (`paragon_core::ai::movement::root_motion`, the exe's `RootMotion` with its quaternions); this is
//! the clip read from the install, the writes of the systems that hold the entity rather than the world
//! ([`with_record`]), and the system that steps the record's pose through the creature's capsule into the rules' place,
//! which the drawing follows.

mod clip;
mod frame;
mod placement;
mod record;
mod sync;

#[cfg(test)]
mod tests;

pub use clip::{GadClip, GadTotals, gad, record_clip, stop_clip_travel_left, totals};
pub use frame::{RootMotionPlugin, RootMotionSet};
pub use record::{RecordView, TransitionPlay, reset_later, with_record, write_record};
