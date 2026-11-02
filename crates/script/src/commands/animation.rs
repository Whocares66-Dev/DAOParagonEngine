//! A PlayAnimation command played: its steps through the animation tables, as the host is asked to show them.

use super::{CommandData, INVALID_DATA, LOOPING, SUCCESSFUL};

/// The animation tables' number among the m2da tables (anim_base and the anim_ files).
pub(super) const TABLE_ANIMATIONS: i32 = 0;

/// What a PlayAnimation's step asks of the host: to go on, showing an animation from now (none:
/// what shows goes on) and stepping it again in so many seconds (0: the next frame); or to end the
/// command with a status, having asked for an animation first where its first step was untimed (a
/// loop with nLoops -1 is played and ended in one step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationStep {
    Run { play: Option<i32>, seconds: f32 },
    End { status: i32, play: Option<i32> },
}

/// A PlayAnimation under way, as its sub-action (37, `0x007A4390`) runs it, read in the exe by
/// lib-agent-2 (2026-10-18, lib-agent-2-playanim.md). Each step first answers
/// COMMAND_FAILED_INVALID_DATA for an animation 0 or one with no `AnimName` in the animation
/// tables (`0x005CAAF0`, the same for every creature). The first plays the animation, timed by its
/// length: a looping one's (the row's `Type` bit 0) times nLoops, a one-shot's once; a time of 0
/// or less is untimed, the step going on at once. Then, a one-shot ended: with bPlayNext its
/// `TransitionTo` is taken up and timed the same way (a looping one by nLoops), else the command
/// ends with 1; a loop ended: nLoops below 0 ends it with COMMAND_LOOPING (2), so nLoops -1 ends it
/// as soon as the loop is reached, the clip going on looping on the creature (the end handler
/// `0x00746E80` does not stop it, inferred); else with bPlayNext the loop's `TransitionTo` (its
/// exit) is played and timed, else it ends with 1; the play-next tail ended, 1. A creature that
/// lacks a clip has its length 0 in the exe, so the step is untimed. A one-shot with bPlayNext whose
/// row has no TransitionTo plays, then takes up animation 0 and fails the next step's test: -3
/// (the exe's quirk, from the code, not seen in play). Departures: the exe's length with no
/// bPlayNext is `AnimationStepLength`, the clip and what it runs on into up to its first loop
/// (`0x006957A0`), here the clip's own (`length`); and the exe leaves a one-shot's TransitionTo to
/// its animation player, where here the host is asked to play it. Not modelled: the speed (float
/// 3), flag 3's cut, an explicit next animation (int 4) and lead time (int 5), none of which a
/// script gives; the pending deactivation's end (+0x421).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayingAnimation {
    pub animation: i32,
    loops: i32,
    next: bool,
    /// The sub-action's int 3: 0 a one-shot playing, 1 a loop, 2 the play-next tail; none before
    /// the first step.
    phase: Option<u8>,
}

impl PlayingAnimation {
    /// A PlayAnimation command's: its animation, nLoops and bPlayNext (the constructor's ints 0 to
    /// 2 as kept here).
    pub fn new(c: &CommandData) -> Self {
        let int = |i: usize| c.ints.get(i).copied().unwrap_or(0);
        Self {
            animation: int(0),
            loops: int(1),
            next: int(2) != 0,
            phase: None,
        }
    }

    /// The animation of a command put back by a load with its set-up done (flag 0 of its sub-action, 0x007A4390): the
    /// animation now playing (the record's int 0) and its phase (int 3), the loops and the play-next from the command.
    pub fn resumed(c: &CommandData, animation: i32, phase: u8) -> Self {
        Self {
            animation,
            phase: Some(phase),
            ..Self::new(c)
        }
    }

    /// The phase it is in (the sub-action's int 3): 0 a one-shot, 1 a loop, 2 the play-next tail; none before the first
    /// step.
    pub fn phase(&self) -> Option<u8> {
        self.phase
    }

    /// One step, at the command's start and each time the last one's time is up; `length` the
    /// seconds of the creature's clip of an animation (0 for one it lacks).
    pub fn step(&mut self, data: &dyn crate::world::game::Data, length: &dyn Fn(i32) -> f32) -> AnimationStep {
        let has_row = |a: i32| {
            a != 0
                && data
                    .m2da_string(TABLE_ANIMATIONS, "AnimName", a, "")
                    .is_some_and(|n| !n.is_empty())
        };
        let looping = |a: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", a, "").unwrap_or(0) & 1 != 0;
        let transition = |a: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", a, "").unwrap_or(0);
        if !has_row(self.animation) {
            return AnimationStep::End {
                status: INVALID_DATA,
                play: None,
            };
        }
        let mut play = None;
        if self.phase.is_none() {
            let (phase, seconds) = if looping(self.animation) {
                (1, length(self.animation) * self.loops as f32)
            } else {
                (0, length(self.animation))
            };
            self.phase = Some(phase);
            play = Some(self.animation);
            if seconds > 0.0 {
                return AnimationStep::Run { play, seconds };
            }
        }
        let (phase, seconds) = match self.phase {
            Some(0) if self.next => {
                let t = transition(self.animation);
                self.animation = t;
                if looping(t) {
                    (1, length(t) * self.loops as f32)
                } else {
                    (2, length(t))
                }
            }
            Some(1) if self.loops < 0 => return AnimationStep::End { status: LOOPING, play },
            Some(1) if self.next => {
                self.animation = transition(self.animation);
                (2, length(self.animation))
            }
            _ => {
                return AnimationStep::End {
                    status: SUCCESSFUL,
                    play,
                };
            }
        };
        self.phase = Some(phase);
        AnimationStep::Run {
            play: (self.animation != 0).then_some(self.animation),
            seconds: seconds.max(0.0),
        }
    }
}
