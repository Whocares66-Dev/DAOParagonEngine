//! Movement's rules as plain data (issue #392): what the exe's movement controller, move update and root motion decide,
//! with positions as arrays (x, y, z in the game's own space, z up) and no engine, physics or clock in them. The app
//! crate (`paragon`, movement/walk.rs, scripting/approach.rs, creature/root_motion.rs) reads its components, calls
//! these and writes the answer back; what comes from PhysX or the walk grid (a sweep's hit, a path) comes in as values
//! it fills.
//!
//! The files: [`movement_controller`] the controller's state and its steps, [`speed`] the speed it wants, eases to and
//! steps by, [`path_follow`] a frame along its path and the facing it keeps, [`anim_controller`] the anim controller
//! (its appearance, input, flags and the tree's weights), [`transition`] the start, stop and turn clips,
//! [`root_motion`] a clip's root motion, [`controller`] the creature's capsule and its interaction with other
//! creatures' sweeps; the frame that runs them is [`frame_step`] and [`frame_update`].

pub mod anim_controller;
pub mod controller;
pub mod creature_stamps;
pub mod frame_step;
pub mod frame_update;
pub mod motion;
pub mod move_to;
pub mod movement_controller;
pub mod path_follow;
pub mod path_search;
pub mod root_motion;
pub mod speed;
pub mod transition;
pub mod undrawn_step;
pub mod walksmooth;

#[cfg(test)]
mod contract_tests;

pub use anim_controller::{
    AppearanceMovement, LeafPhase, MoveFlags, MoveInput, MoveShare, MoveTweens, MoveWeights, WEIGHT_RATE,
    anim_move_flags, compute_move_flags, load_appearance, on_anim_event,
};
pub use controller::{
    apply_controller_interaction, controller_included, disable_controller_collision, enable_controller_collision,
    interaction_count, no_capsule_move, obstacles, plain_placed, refresh_controller_interaction,
    set_controller_interaction_count,
};
pub use path_follow::*;
pub use root_motion::{plain_placement, root_step_ms};
pub use speed::*;
pub use transition::{ANIM_MODE_STOP, get_transition_clip_id, stop_clip_travel_left};

/// The movement controller's state (`MovementController` +0xF0, `SetState` 0x00A63800).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// 0: standing.
    #[default]
    Idle,
    /// 1 or 2: following its path.
    Moving,
    /// 3: its path done, its stop clip (if any) carrying it the rest of the way.
    Stopping,
    /// 4: a standing turn toward its desired facing.
    Turning,
}
