//! The movement controller's transition rules (#353, #351): which start, stop and turn clip a move takes and how its
//! root motion is scaled, as `MovementController` and `MovementAnimController` choose them (DAOLib dev/ANIMATION.md,
//! "Transition clips"). The app's movement/transition.rs keeps the clips read from the install and the walker they are
//! played on.

mod locomotion;
pub use locomotion::{
    ANIM_MODE_STOP, START_BACKWARD_ROW, UNSCALED, forgets_stop_row, get_transition_clip_id, restarts_start, start_row,
    start_translation_scale, stop_clip_travel_left, stop_row, stop_translation_scale, stop_trigger_guard,
};
mod animation;
pub use animation::{
    AnimMode, EndsIn, Handover, Held, IdlePause, Kind, LEFT_ANIMATION_RATE, LeftFade, LoopWeights, MOVEMENT_ANIMATION,
    NoMotion, RUN_LOOP_ROWS, WALK_LOOP_ROWS, end_transition, enter_idle, play_transition, takes_set_transition,
    update_no_motion,
};
mod turning;
pub use turning::{TurnClip, enter_turn_in_place, fast_turn, turn_rate, turn_row, turn_yaw_scale, turns_left};
