//! A creature's animation as game logic: what its body plays, and what the rest of the game reads off it. The game
//! never samples a pose; it decides which row of the Animations table a body plays, how one clip hands over to the
//! next, what a clip's marks tell the game, and when a body at rest twitches. The pose itself, and the clips' weights
//! as Bevy blends them, are the app's (crates/paragon's creature/).
//!
//! The mechanisms, in the order a play runs through them:
//! - [`play`]: a play of a row: the blend code, the look rows queued as requests, the replacement, the pause's speed;
//! - [`playing`]: the rows the body is playing, played before and will play next;
//! - [`trees`]: the creature's animation trees in the order a row's clip is looked for in them;
//! - [`clip_events`]: a clip's marks handed out a frame later to their readers; [`clip_end`]: a clip's end and its
//!   BlendStart, the hand-on to the next row;
//! - [`idle_twitch`]: the twitch of a creature standing idle; [`body_overlay`]: the overlay clip's weight;
//! - [`clip_set`]: the weight tween, the exe's rule for how a weight moves.
//!
//! The controllers that sit on these (the movement's animation, root motion, the look-at, the sync tie) are
//! [`look_at`], [`sync_align`] and `ai/movement`; the appearance is [`character`], the face [`face`], the body tilt
//! [`tilt`]. Rotations are [`crate::math::Quat`] (x, y, z, w) and places [`crate::math::Vec3`] (the game's own space, z
//! up).

pub use paragon_anim::{body_overlay, clip_set, clip_time, controllers, face};

#[cfg(test)]
mod animation_tests;
pub mod body_trees;
pub mod character;
pub mod clip_end;
pub mod clip_events;
#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod controller_contract_tests;
pub mod idle_twitch;
pub mod look_at;
pub mod looking;
mod looping;
pub(crate) use looping::next_animation;
pub mod play;
pub mod playing;
pub mod rows;
pub mod sync_align;
#[cfg(test)]
mod tests;
pub mod tilt;
mod timing;
pub mod trees;

pub use looping::{
    ANIM_TYPE_LOOPS, ClipNodeLoops, StateRows, body_animation_loops, first_looping_row, is_animation_looping,
    skip_to_state_loop,
};
pub use timing::{
    StepRows, animation_length, animation_step_length, animation_time_ms, event_time_ms,
    get_deathblow_attack_animation_id, get_killer_death_animation, get_node_length_by_id,
};

/// Frames a figure goes unseen before it is let go unposed.
pub const POSE_GATE_GRACE: u8 = 2;

/// The app's pose gate (creature/pose_gate.rs; a rule of Paragon's own, no exe address): what a gate does this
/// frame, from whether the figure was seen: the frames unseen so far, and whether it holds (true),
/// lets go (false) or changes nothing (none).
pub fn pose_gate_step(unseen: u8, seen: bool, held: bool) -> (u8, Option<bool>) {
    if seen {
        (0, held.then_some(false))
    } else {
        let unseen = unseen.saturating_add(1);
        (unseen, (unseen >= POSE_GATE_GRACE && !held).then_some(true))
    }
}
