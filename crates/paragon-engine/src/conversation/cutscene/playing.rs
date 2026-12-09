//! The playing cutscene's lifecycle, tracks and presentation.

mod adapter;
mod animations;
mod lifecycle;
mod look;
mod media;
mod picture;
mod sampling;
mod stepping;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) use adapter::step_times;
pub(super) use animations::{ani_hacks, idle_clip};
pub(super) use media::{face_moves_head, line_text};
pub(crate) use sampling::value_at;
pub(super) use sampling::{live, quat, stage_pose};
pub(super) use stepping::StepBuffers;
