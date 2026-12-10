//! The cutscene player's step over its actors (`CutscenePlayer::Step` 0x007DD4C0 down to each action's `Update`): which
//! action runs at a time, what it does to its actor's place, turn and the player's own state, and what the crossings
//! between the action categories do. The host (the app) owns what draws an actor and reads the files; it gives the step
//! the cut as plain data ([`Actor`], [`Action`]), answers its questions ([`Host`]: a curve's value, a clip's travel,
//! the stage file, the ground) and keeps each actor's [`ActorState`] beside its own handles.

mod action_update;
mod animation;
mod placement;
mod state;
mod timeline;

pub use action_update::{action_toggle_physics_update, shake, update_action};
pub use animation::{animation_update, cross_twenty, gad_update, remove_animations_not_covering, rotate_gad_delta};
pub use placement::{
    ROOM_MOVE_EPSILON, SNAP_FAR_RANGE, SNAP_NEAR_RANGE, action_jump_to_place_on_bind, action_jump_to_place_update,
    get_ground_delta, get_position, heading_turn, jump_to_place_pose, set_model_place, snap_to_walkmesh,
    step_update_room, step_updates_room, track_orientation, track_position, track_velocity, update_room,
};
pub use state::{Action, Actor, ActorState, Ctx, Host, JumpPose, Light, Link, PlayerState, StepPositions};
pub use timeline::{advance, cross_fifty, step_substeps, update_between_categories};

/// What a weight curve's value is divided by (`clamp(curve 0 / 100, 0, 1)`: the double at 0x00AED110, `FDIV` at
/// 0x007DB450, clamped 0x007DB45A to 0x007DB486).
pub(super) const WEIGHT_SCALE: f32 = 100.0;

#[cfg(test)]
mod tests;
