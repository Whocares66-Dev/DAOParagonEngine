//! A PlayAnimation command played: its steps through the animation tables, as the host is asked to show them.

use super::{CommandData, INVALID_DATA, LOOPING, SUCCESSFUL};

/// The animation tables' number among the m2da tables (anim_base and the anim_ files).
pub(crate) const TABLE_ANIMATIONS: i32 = 0;

/// The blend of a play call (`CCCreature::Play`, 0x006AA7E0, its third argument; DAOLib dev/ANIMATION.md, "The play call"):
/// a rate in weight a second, so a fade from 0 to 1 lasts 1 / rate, or one of the codes the call resolves first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blend {
    /// A rate: 2.5 by default (0xB03B08, 0.4 s), 3.0 for a clip the animation player follows on to (0xAE7130, 1/3 s),
    /// 1000 / the lead time for a chain's next clip (0x007A47CB).
    Rate(f32),
    /// -1.0 (0xAE2E00): the weight jumps at once, bBlendIn = FALSE (0x00815100).
    Instant,
    /// -2.0 (0xAFF63C): 20 % of the clip's step length, the exit clip of a play-next chain (0x007A4748; 0x0069B3D0 turns
    /// the code into the rate 1000 / (0.20 x the length in ms)).
    ExitClip,
}

impl Blend {
    /// A script PlayAnimation's, 2.5.
    pub const DEFAULT: Blend = Blend::Rate(2.5);
    /// A clip's TransitionTo taken up on its end (the Done handler, 0x00696C50), 3.0.
    pub const TRANSITION: Blend = Blend::Rate(3.0);

    /// The fade's seconds for a clip whose step is `step_length` seconds long.
    pub fn seconds(self, step_length: f32) -> f32 {
        match self {
            Blend::Rate(rate) if rate > 0.0 => 1.0 / rate,
            Blend::Rate(_) | Blend::Instant => 0.0,
            Blend::ExitClip => 0.2 * step_length.max(0.0),
        }
    }
}

/// What a PlayAnimation's step asks of the host: to go on, showing an animation from now (none:
/// what shows goes on) at a blend and stepping it again in so many seconds (0: the next frame); or to
/// end the command with a status, having asked for an animation first where its first step was untimed
/// (a loop with nLoops -1 is played and ended in one step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationStep {
    Run {
        play: Option<i32>,
        seconds: f32,
        blend: Blend,
    },
    End {
        status: i32,
        play: Option<i32>,
        blend: Blend,
    },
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
/// `PlayAnimationEnd` 0x00746E80 and `EndShared` 0x00746900 stop no animation: neither calls the animation player); else with bPlayNext the loop's `TransitionTo` (its
/// exit) is played and timed, else it ends with 1; the play-next tail ended, 1. A creature that
/// lacks a clip has its length 0 in the exe, so the step is untimed. A one-shot with bPlayNext whose
/// row has no TransitionTo plays, then takes up animation 0 and fails the next step's test: -3
/// (the exe's quirk, from the code, not seen in play).
///
/// The blends: the first clip at 2.5, or at once where bBlendIn is FALSE (the constructor's int 7 = 2, 0x0066FC20), or at 3.0
/// where a queued block's int 7 is 1 (0x007A456B: the evade's, `PlayMissEvadeReaction` 0x006AAE20); the
/// loop's exit at -2.0, a fifth of its length (0x007A4748); a chain's next clip, taken up by the sub-action (an explicit
/// next animation, int 4, or a lead time, int 5), at 1000 / the lead (0x007A47CB), the step ending the lead before the
/// clip does (0x007A1AE0), the lead 100 ms at least for an explicit next that is not the TransitionTo (0x007A4530);
/// the TransitionTo itself, which the exe leaves to its animation player, at 3.0 (the Done handler).
///
/// Departures: the exe's length with no bPlayNext is `AnimationStepLength`, the clip and what it runs on into up to its
/// first loop (`0x006957A0`), here the clip's own (`length`); and the exe leaves a one-shot's TransitionTo to its
/// animation player, where here the host is asked to play it. Not modelled: the speed (float 3), flag 3's cut and
/// flag 6, which no script gives; the pending deactivation's end (+0x421).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayingAnimation {
    pub animation: i32,
    loops: i32,
    next: bool,
    /// bBlendIn (the constructor's int 7 = 2 where it is FALSE).
    blend_in: bool,
    /// The data's int 7 is 1 (a queued block's, [`BLOCK_BLEND_FOLLOW_ON`]): the first clip fades in at 3.0 (0x007A456B).
    follow_on: bool,
    /// The explicit next animation (int 4) and the lead time in ms (int 5).
    explicit: i32,
    lead: i32,
    /// The sub-action's int 3: 0 a one-shot playing, 1 a loop, 2 the play-next tail; none before
    /// the first step.
    phase: Option<u8>,
}

/// The ints a PlayAnimation command carries here before the tree kind of a mode's change: `[animation, nLoops, play next, blend in,
/// next, lead]` (`PlayingAnimation::new`); the sub-action's data ints go to 6 (`CSSubActionHandler::PlayAnimation` 0x007A4390).
pub const COMMAND_INTS: usize = 6;

/// A PlayAnimation command's ints for the row, blending in, with the tree `kind` after them (a mode's `ApplyAnimationTree` kind,
/// the exe's data int 1 of `QueuePlayAnimation` 0x0073D150, stored at 0x0073D1A1): no loops, no play next, no explicit next, no
/// lead. In the exe that int 1 is the kind only, not a loop count: `PlayAnimationStart` (0x00744870) copies ints 0, 2, 4, 5, 7 and
/// float 3 to the play's sub-action 37 and reads int 1 for the tree's sub-action 5 alone, so here the kind has its own slot and
/// the play's loops stay 0. The block's float 3 (1.0 from the mode and the evade, 0x0073D1C1) is the play's speed, which
/// `CSSubActionHandler::PlayAnimation` (0x007A4390) applies only above 0 and which at 1.0 leaves the length and rate as they are.
pub fn command_ints(row: i32, kind: i32) -> Vec<i32> {
    vec![row, 0, 0, 1, 0, 0, kind]
}

/// The index, in a PlayAnimation command's ints here, of the block's blend as `QueuePlayAnimation` (0x0073D150) stores it
/// (the exe's data int 7, 0x0073D1B5 to 0x0073D1BD): after the tree kind. A script's command has no such int (its bBlendIn
/// is int 3 here).
pub const BLOCK_BLEND_INT: usize = COMMAND_INTS + 1;

/// The block's blend (data int 7) that plays the first clip at 3.0 where 2.5 is the default
/// (`CSSubActionHandler::PlayAnimation` 0x007A4390: `CMP EAX, 0x1` at 0x007A456B, the float at 0x00AE7130).
pub const BLOCK_BLEND_FOLLOW_ON: i32 = 1;

/// A PlayAnimation command's ints as `QueuePlayAnimation` (0x0073D150) makes them of a block with a blend of its own (the
/// block's +4, the data's int 7): [`command_ints`] of the row and the kind (the block's +8), then the blend at
/// [`BLOCK_BLEND_INT`].
pub fn block_ints(row: i32, kind: i32, blend: i32) -> Vec<i32> {
    let mut ints = command_ints(row, kind);
    ints.push(blend);
    ints
}

impl PlayingAnimation {
    /// A PlayAnimation command's: its animation, nLoops, bPlayNext and bBlendIn (the constructor's ints 0 to 2 and 7,
    /// kept here as ints 0 to 3); ints 4 and 5 are the sub-action's explicit next and lead, which no script gives. A
    /// queued block's blend of 1 ([`BLOCK_BLEND_INT`]) is the 3.0 fade.
    pub fn new(c: &CommandData) -> Self {
        let int = |i: usize| c.ints.get(i).copied().unwrap_or(0);
        Self {
            animation: int(0),
            loops: int(1),
            next: int(2) != 0,
            blend_in: c.ints.get(3).is_none_or(|&b| b != 0),
            follow_on: c.ints.get(BLOCK_BLEND_INT) == Some(&BLOCK_BLEND_FOLLOW_ON),
            explicit: int(4),
            lead: int(5),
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

    /// Whether the next step is the sub-action's set-up (its flag 0 still clear, `CSSubActionHandler::PlayAnimation`
    /// 0x007A4390: before the first step). The set-up plays the clip and then, for a creature, `CCCreature::DropWalk`
    /// (0x006A2A20, at 0x007A4636): the path cleared and the movement state set to 0, so a stop the command's own start
    /// asked for (`EndShared`'s `RequestStop`, state 3) never plays its clip. The step answers for an animation with no row
    /// before any of that ([`AnimationStep::End`] with `INVALID_DATA`), and so drops nothing.
    pub fn drops_walk(&self, step: &AnimationStep) -> bool {
        self.phase.is_none() && !matches!(step, AnimationStep::End { status, .. } if *status == INVALID_DATA)
    }

    /// The phase it is in (the sub-action's int 3): 0 a one-shot, 1 a loop, 2 the play-next tail; none before the first
    /// step.
    pub fn phase(&self) -> Option<u8> {
        self.phase
    }

    /// When the step is next due for a clip of `duration` seconds: it runs until the time left is the lead; a
    /// duration of 0 or less is untimed (0x007A1AE0).
    fn wake(&self, duration: f32) -> f32 {
        if duration > 0.0 {
            (duration - self.lead as f32 / 1000.0).max(0.0)
        } else {
            0.0
        }
    }

    /// One step, at the command's start and each time the last one's time is up; `length` the
    /// seconds of the creature's clip of an animation (0 for one it lacks).
    pub fn step(&mut self, data: &dyn crate::world::game::Data, length: &dyn Fn(i32) -> f32) -> AnimationStep {
        // GetAnimNameOrEmpty (0x005CB810): a row with no name is no row.
        let has_row = |a: i32| a != 0 && !crate::animation::rows::name_or_empty(data, a).is_empty();
        let looping = |a: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", a, "").unwrap_or(0) & 1 != 0;
        let transition = |a: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", a, "").unwrap_or(0);
        if !has_row(self.animation) {
            return AnimationStep::End {
                status: INVALID_DATA,
                play: None,
                blend: Blend::DEFAULT,
            };
        }
        let next = self.next || self.explicit != 0;
        let mut play = None;
        let mut first = Blend::DEFAULT;
        if self.phase.is_none() {
            if self.explicit != 0 && self.explicit != transition(self.animation) {
                self.lead = self.lead.max(100);
            }
            let (phase, seconds) = if looping(self.animation) {
                (1, length(self.animation) * self.loops as f32)
            } else {
                (0, length(self.animation))
            };
            self.phase = Some(phase);
            play = Some(self.animation);
            // The data's int 7 (0x007A4566): 1 is 3.0, 2 at once, any other 2.5.
            if !self.blend_in {
                first = Blend::Instant;
            } else if self.follow_on {
                first = Blend::TRANSITION;
            }
            let wake = self.wake(seconds);
            if wake > 0.0 {
                return AnimationStep::Run {
                    play,
                    seconds: wake,
                    blend: first,
                };
            }
        }
        let (phase, seconds, blend) = match self.phase {
            Some(0) if next => {
                let own = transition(self.animation);
                let t = if self.explicit != 0 { self.explicit } else { own };
                let blend = if self.lead > 0 {
                    Blend::Rate(1000.0 / self.lead as f32)
                } else if t != own {
                    Blend::Instant
                } else {
                    Blend::TRANSITION
                };
                self.animation = t;
                if looping(t) {
                    (1, length(t) * self.loops as f32, blend)
                } else {
                    (2, length(t), blend)
                }
            }
            Some(1) if self.loops < 0 => {
                return AnimationStep::End {
                    status: LOOPING,
                    play,
                    blend: first,
                };
            }
            Some(1) if next => {
                self.lead = 0;
                self.animation = transition(self.animation);
                (2, length(self.animation), Blend::ExitClip)
            }
            _ => {
                return AnimationStep::End {
                    status: SUCCESSFUL,
                    play,
                    blend: first,
                };
            }
        };
        self.phase = Some(phase);
        AnimationStep::Run {
            play: (self.animation != 0).then_some(self.animation),
            seconds: self.wake(seconds),
            blend,
        }
    }
}
