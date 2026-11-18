//! The game modes' requirements: a conversation's staging, the dialogue mode's rules (`GameModeDialog`) and the cut's
//! stage (`CutscenePlayer::SetStageByTag`), a file a mechanism: the stage a line's cut stands on, the close-up of a line
//! with no cut, the line's time, voice and replies, and the conversation's beginning. These rules are given values (the
//! speaker's place and facing, the partner, the entries, the voice) and answer values, so a test needs no world: the
//! fixtures here are the exe's own arithmetic a case is compared with. The component: the dialogue mode's staging
//! (`GameModeDialog`, with the cut's stage it asks of `CutscenePlayer::SetStageByTag`).

use super::*;
use crate::math::Vec3;

mod begin;
mod line;
mod shot;
mod stage;
