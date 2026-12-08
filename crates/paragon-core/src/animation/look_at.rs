//! The look-at's rules (issue #392; creature/lookat.rs is the Bevy side): where a creature's body, head and eyes turn,
//! how far and how fast, who it glances at and the weights of the clips that show it. Lib-agent-2's reading of the
//! engine (DAOLib dev/ANIMATION.md "Look-at"), checked here in the exe: `PartLookAtController::Update` 0x007F53E0,
//! `LookAt::Apply` 0x006CA990 and `ApplyPart` 0x006CA150, `PartConfig::Load` 0x007F5C40, `LookAt::Update` 0x006CAD80
//! (the glance decision, the candidates, the turn-speed multiplier), `GetObjectEyePlacement` 0x006CABF0,
//! `FillAttackTargetSlot` 0x006CACD0.
//!
//! Angles are radians from the creature's facing: the yaw toward +x negative as the game measures it (0 straight
//! ahead), the pitch up positive.

mod aim;
mod parts;
mod placement;
mod targets;

pub use aim::{
    AIM_LIMIT_DEGREES, Aim, FAR_SNAP_SECONDS, LookStep, Mode, angles, clamp_degrees, controlled_look_offset,
    model_level_at_most_2_or_null, update_look_at,
};
pub use parts::{
    Controller, FRAME_SECONDS, PartConfig, Parts, Pose, RawRow, SNAP_STEP, Switches, WRITE_THRESHOLD, Which,
    limit_target, normalized_to_clip_time, start_clips_sweep_length,
};
pub use placement::{
    AimInfo, EYE_HOOKS, EyePlacement, ModelPose, eyes_from_model, eyes_of, get_model_placement, model_eye_placement,
    model_eye_rotation, object_eye_placement,
};
pub use targets::{
    AttackSlot, CursorHover, Glance, Globals, SLOT_LIMIT, Slot2, attack_slot, attack_slot_from_target, pick,
    set_target_slot,
};

#[cfg(test)]
mod tests;
