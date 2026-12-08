//! The movement controller's run blend and motion class (`MovementAnimController`, #368; read for #351 as DAOLib
//! dev/ANIMATION.md's "movement tree" and the reconciled readings of the animation controllers).
//!
//! The tree's `Run` weight is the controller's run blend, and `Walk` the rest; the motion class is what the
//! transitions, the start and stop clips and the animation events ask for.
//!
//! The run's lean into a turn (#353; `LeanController`, read for #351: its update 0x00A6DEE0, its decay 0x00A6DDC0,
//! and the movement controller's weights 0x00A6B7A0 → 0x00A69BD0).
//!
//! Each frame of a run forward out of combat with no strafe (the movement controller, 0x00A6A9A0), the lean follows the
//! turn: the angle between last frame's heading and this one's over the frame's time, a full lean at 90 degrees a
//! second, signed by the turn's side (a left turn negative). It moves toward that at a rate that grows by half each
//! frame, up to 0.002 a millisecond, or up to 0.05 when the turn reverses; when the heading holds it decays to 0 the
//! same way. The run's `runleanl` takes the negative lean, `runleanr` the positive, and `runf` (and `walkf`) the rest,
//! 1 - |lean|. The controller is asked only while those hold (0x00A6A9A0: no combat, both lean clips present, the run
//! speed, and the move flags' strafe bits 0x10 and 0x20 clear, which 0x00A6A0B0 sets only while strafing, i.e. in
//! combat, so out of combat they are always clear); a frame it is not asked gives lean 0 and leaves the controller's
//! heading and lean as they were, so a run resumed after a slower stretch starts from the old heading. It is reset only
//! on entering idle (EnterIdle 0x00A6ABF0) and stop (0x00A6AD50) (0x00A6E200).

mod lean;
mod weights;

#[cfg(test)]
mod tests;

pub use lean::{Lean, compute_run_lean};
pub use weights::{MotionWeights, run_blend, update_motion_weights};
