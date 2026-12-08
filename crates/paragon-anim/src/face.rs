//! A face's clock, hold and fade (issue #392; creature/face.rs is the Bevy side): the engine's FaceFX player as DAOLib
//! dev/ANIMATION.md "The face" reads it (PlayVO 0x00A5DA60, the face player 0x0084EEF0, `StopAnimation` 0x0084EC40, the
//! player's `Update` 0x00850FB0), and the pose it puts on the bones ([`FacePose`], `ApplyPose` 0x0084F550, #470).

mod bind;
mod clock;
mod pose;

pub use bind::{BIND_ROOTS, bind_levels, bone_takes, head_base_subtree};
pub use clock::{
    FADE, FADE_PER_SECOND, Instance, Step, Tick, clock_position, face_duration, face_time, fade_weight, line_of, step,
};
pub use pose::{CONSTRUCTED_LEVEL, EMOTIONS, FaceFrame, FacePose, HandedBone, PoseEntry, REST_TURN, Update};

#[cfg(test)]
mod tests;
