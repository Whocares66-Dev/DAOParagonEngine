//! A PlayAnimation command played: its steps through the animation tables, as the host is asked to show them.

use super::{CommandData, INVALID_DATA, LOOPING, SUCCESSFUL};
use crate::tables::anim_base;
use crate::world::game::Data;

/// The blend of a play call (`CCCreature::Play`, 0x006AA7E0, its third argument; DAOLib dev/ANIMATION.md, "The play
/// call"): a rate in weight a second, so a fade from 0 to 1 lasts 1 / rate, or one of the codes the call resolves
/// first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blend {
    /// A rate: 2.5 by default (0xB03B08, 0.4 s), 3.0 for a clip the animation player follows on to (0xAE7130, 1/3 s),
    /// 1000 / the lead time for a chain's next clip (0x007A47CB).
    Rate(f32),
    /// -1.0 (0xAE2E00): the weight jumps at once, bBlendIn = FALSE (0x00815100).
    Instant,
    /// -2.0 (0xAFF63C): 20 % of the clip's step length, the exit clip of a play-next chain (0x007A4748; 0x0069B3D0
    /// turns the code into the rate 1000 / (0.20 x the length in ms)).
    ExitClip,
}

impl Blend {
    /// A script PlayAnimation's, 2.5.
    pub const DEFAULT: Self = Self::Rate(2.5);
    /// A clip's TransitionTo taken up on its end (the Done handler, 0x00696C50), 3.0.
    pub(crate) const TRANSITION: Self = Self::Rate(3.0);

    /// The blend argument the play call passes (`CCCreature::Play`'s, 0x006AA7E0): the rate, -1.0, or the code -2.0.
    pub fn code(self) -> f32 {
        match self {
            Self::Rate(rate) => rate,
            Self::Instant => crate::animation::play::BLEND_AT_ONCE,
            Self::ExitClip => crate::game::performing::BLEND_CODE_FIFTH,
        }
    }

    /// The fade's seconds for a clip whose step is `step_length` seconds long.
    pub fn seconds(self, step_length: f32) -> f32 {
        match self {
            Self::Rate(rate) if rate > 0.0 => 1.0 / rate,
            Self::Rate(_) | Self::Instant => 0.0,
            Self::ExitClip => 0.2 * step_length.max(0.0),
        }
    }
}

/// The first clip runs once, even when the same step starts its successor or ends.
/// Placement takes this clip's scaled length before loops or transition lead change the wait.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstClip {
    pub row: i32,
    pub blend: Blend,
    pub length_ms: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationStep {
    Run {
        first: Option<FirstClip>,
        /// A successor the command must play itself. Done handles ordinary transitions.
        play: Option<i32>,
        seconds: f32,
        blend: Blend,
    },
    End {
        first: Option<FirstClip>,
        status: i32,
    },
}

/// What `CSSubActionHandler::PlayAnimation` (0x007A4390) asks of the creature it runs on, the host's answers.
pub struct PlayRows<'a> {
    /// `CCCreature::AnimationLength` (0x00694E50) of a row, seconds: the clip's own node.
    pub length: &'a dyn Fn(i32) -> f32,
    /// `CCCreature::AnimationStepLength` (0x006957A0) of a row, seconds: the clip and what it runs on into up to its
    /// first loop.
    pub step_length: &'a dyn Fn(i32) -> f32,
    /// `CCObject::IsAnimationLooping` (0x00695390) of a row on the creature.
    pub loops: &'a dyn Fn(i32) -> bool,
    /// The object's deactivation pending (its byte +0x421, `CMP byte ptr [EBX + 0x421], 0x0` at 0x007A478B).
    pub deactivating: bool,
}

/// A PlayAnimation under way, as its sub-action (37, `0x007A4390`) runs it, read in the exe by
/// lib-agent-2 (2026-10-18, lib-agent-2-playanim.md). Each step first answers
/// COMMAND_FAILED_INVALID_DATA for an animation 0 or one with no `AnimName` in the animation
/// tables (`0x005CAAF0`, the same for every creature). The first plays the animation, timed by its
/// length: a looping one's (`IsAnimationLooping` 0x00695390) times nLoops, a one-shot's once; a time of 0
/// or less is untimed, the step going on at once. Then, a one-shot ended: with bPlayNext its
/// `TransitionTo` is taken up and timed the same way (a looping one by nLoops), else the command
/// ends with 1; a loop ended: nLoops below 0 ends it with COMMAND_LOOPING (2), so nLoops -1 ends it
/// as soon as the loop is reached, the clip going on looping on the creature (the end handler
/// `PlayAnimationEnd` 0x00746E80 and `EndShared` 0x00746900 stop no animation: neither calls the animation player);
/// else with bPlayNext the loop's `TransitionTo` (its exit) is played and timed, else it ends with 1; the play-next
/// tail ended, 1. A creature that lacks a clip has its length 0 in the exe, so the step is untimed. A one-shot with
/// bPlayNext whose row has no TransitionTo plays, then takes up animation 0 and fails the next step's test: -3
/// (the exe's quirk, from the code, not seen in play).
///
/// The blends: the first clip at 2.5, or at once where bBlendIn is FALSE (the constructor's int 7 = 2, 0x0066FC20), or
/// at 3.0 where a queued block's int 7 is 1 (0x007A456B: the evade's, `PlayMissEvadeReaction` 0x006AAE20); the
/// loop's exit at -2.0, a fifth of its length (0x007A4748); a chain's next clip, taken up by the sub-action (an
/// explicit next animation, int 4, or a lead time, int 5), at 1000 / the lead (0x007A47CB), the step ending the lead
/// before the clip does (0x007A1AE0), the lead 100 ms at least for an explicit next that is not the TransitionTo
/// (0x007A4530); the TransitionTo itself, which the exe leaves to its animation player, at 3.0 (the Done handler).
///
/// A play another command adds ([`PlayingAnimation::added_by_start`], a deathblow’s cast)
/// carries its clip's placement (flags 1 and 2, floats 1 and 2, vector 1) and flag 5, the controller interaction count,
/// which the step's driver carries out (`carry_out/step/play_animation.rs`). Not modelled: flag
/// 3's cut, flag 6 (the play skipped for the clip already playing) and int 6, which neither
/// `Commands::PlayAnimationStart` (0x00744870) nor the deathblow's start sets. For a command's own play the set-up
/// still calls `ApplyAnimationPlacement` (0x007A3370, at 0x007A460D) with an empty placement: no target is set, and
/// only the root motion's end time is stored, 101 ms (float 1 of 0 times the length, raised to 0x65), which nothing
/// reads with no target to ease to; it is not kept here.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayingAnimation {
    pub animation: i32,
    loops: i32,
    next: bool,
    /// bBlendIn (the constructor's int 7 = 2 where it is FALSE).
    blend_in: bool,
    /// The data's int 7 is 1 (a queued block's, [`BLOCK_BLEND_FOLLOW_ON`]): the first clip fades in at 3.0
    /// (0x007A456B).
    follow_on: bool,
    /// The explicit next animation (int 4) and the lead time in ms (int 5).
    explicit: i32,
    lead: i32,
    /// The sub-action's int 3: 0 a one-shot playing, 1 a loop, 2 the play-next tail; none before
    /// the first step.
    phase: Option<u8>,
    /// Flag 5: the creature's movement controller is counted out of the others' way from the first run until the play's
    /// time is out (0x007A462F, 0x007A467E).
    counted_out: bool,
    /// The first clip's placement (the sub-action's flags 1 and 2, floats 1 and 2 and vector 1, read at 0x007A4590).
    placement: Option<crate::game::sync::Placement>,
    /// Float 3, the first clip's speed, taken only above 0 (else 1.0), which divides the set-up's length
    /// (0x007A4390): a block's speed (`QueuePlayAnimation` 0x0073D150), a ranged aim's clip length over the attack's
    /// duration (`QueueAimFireIfSeen` 0x007A4DD0).
    pub(crate) speed: f32,
}

/// The ints a PlayAnimation command carries here before the tree kind of a mode's change: `[animation, nLoops, play
/// next, blend in, next, lead]` (`PlayingAnimation::new`); the sub-action's data ints go to 6
/// (`CSSubActionHandler::PlayAnimation` 0x007A4390).
pub(crate) const COMMAND_INTS: usize = 6;

/// A PlayAnimation command's ints for the row, blending in, with the tree `kind` after them (a mode's
/// `ApplyAnimationTree` kind, the exe's data int 1 of `QueuePlayAnimation` 0x0073D150, stored at 0x0073D1A1): no loops,
/// no play next, no explicit next, no lead. In the exe that int 1 is the kind only, not a loop count:
/// `PlayAnimationStart` (0x00744870) copies ints 0, 2, 4, 5, 7 and float 3 to the play's sub-action 37 and reads int 1
/// for the tree's sub-action 5 alone, so here the kind has its own slot and the play's loops stay 0. The block's float
/// 3 (1.0 from the mode and the evade, 0x0073D1C1) is the play's speed, which `CSSubActionHandler::PlayAnimation`
/// (0x007A4390) applies only above 0 and which at 1.0 leaves the length and rate as they are.
#[cfg(test)]
pub(crate) fn command_ints(row: i32, kind: i32) -> Vec<i32> {
    animation_ints(row, kind).to_vec()
}

fn animation_ints(row: i32, kind: i32) -> [i32; COMMAND_INTS + 1] {
    [row, 0, 0, 1, 0, 0, kind]
}

/// The index, in a PlayAnimation command's ints here, of the block's blend as `QueuePlayAnimation` (0x0073D150) stores
/// it (the exe's data int 7, 0x0073D1B5 to 0x0073D1BD): after the tree kind. A script's command has no such int (its
/// bBlendIn is int 3 here).
pub(crate) const BLOCK_BLEND_INT: usize = COMMAND_INTS + 1;

/// The block's blend (data int 7) that plays the first clip at 3.0 where 2.5 is the default
/// (`CSSubActionHandler::PlayAnimation` 0x007A4390: `CMP EAX, 0x1` at 0x007A456B, the float at 0x00AE7130).
pub(crate) const BLOCK_BLEND_FOLLOW_ON: i32 = 1;

/// The data's int 7 that plays the first clip at once, bBlendIn FALSE (the constructor's int 7 = 2, 0x0066FC20; the
/// rate -1.0 at 0x007A4566).
pub(crate) const BLEND_CODE_INSTANT: i32 = 2;

/// A PlayAnimation command's ints as `QueuePlayAnimation` (0x0073D150) makes them of a block with a blend of its own
/// (the block's +4, the data's int 7): `animation_ints` of the row and the kind (the block's +8), then the blend at
/// [`BLOCK_BLEND_INT`].
pub(crate) fn block_ints(row: i32, kind: i32, blend: i32) -> Vec<i32> {
    animation_ints(row, kind).into_iter().chain([blend]).collect()
}

impl PlayingAnimation {
    /// A PlayAnimation command's: its animation, nLoops, bPlayNext and bBlendIn (the constructor's ints 0 to 2 and 7,
    /// kept here as ints 0 to 3); ints 4 and 5 are the sub-action's explicit next and lead, which no script gives. A
    /// queued block's blend of 1 ([`BLOCK_BLEND_INT`]) is the 3.0 fade.
    pub fn new(c: &CommandData) -> Self {
        Self {
            animation: c.int(0),
            loops: c.int(1),
            next: c.int(2) != 0,
            blend_in: c.ints.get(3).is_none_or(|&b| b != 0),
            follow_on: c.int(BLOCK_BLEND_INT) == BLOCK_BLEND_FOLLOW_ON,
            explicit: c.int(4),
            lead: c.int(5),
            phase: None,
            counted_out: false,
            placement: None,
            speed: c.floats.get(3).copied().unwrap_or(0.0),
        }
    }

    /// The play another command's start adds for one of its clips (`CCObject::AddPlayAnimationSubAction` 0x007A5FC0, as
    /// `Commands::DeathblowStart` 0x00745E10 calls it for its cast): the row once at the default blend, with no next
    /// clip. `placement` is the clip's, as the adding worked it out (`ComputeClipPlacement` 0x007A5A30); with
    /// `counted_out` (flag 5) the creature's movement controller is out of the others' way while the play lasts.
    pub(crate) fn added_by_start(
        animation: i32,
        placement: Option<crate::game::sync::Placement>,
        counted_out: bool,
    ) -> Self {
        Self {
            animation,
            loops: 0,
            next: false,
            blend_in: true,
            follow_on: false,
            explicit: 0,
            lead: 0,
            phase: None,
            counted_out,
            placement,
            speed: 0.0,
        }
    }

    /// Whether the creature's movement controller is still counted out for this play (its flag 5).
    pub(crate) fn counted_out(&self) -> bool {
        self.counted_out
    }

    /// The controller counted in again: flag 5 cleared (`SetFlag(5, 0)` at 0x007A4690).
    pub(crate) fn count_in(&mut self) {
        self.counted_out = false;
    }

    /// The first clip's placement, where the play was added with one.
    pub fn placement(&self) -> Option<crate::game::sync::Placement> {
        self.placement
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

    /// The lead in ms the sub-action's data holds now (its int 5): the command's, at least 100 for an explicit next
    /// that is not the TransitionTo once set up (0x007A4530), and 0 once a step's end has taken up the next clip
    /// (0x007A46FF, 0x007A47F2).
    pub fn lead(&self) -> i32 {
        self.lead
    }

    pub(super) fn saved_ints(&self, tree_kind: i32) -> [i32; 8] {
        let blend = if !self.blend_in {
            BLEND_CODE_INSTANT
        } else if self.follow_on {
            BLOCK_BLEND_FOLLOW_ON
        } else {
            0
        };
        [
            self.animation,
            tree_kind,
            self.loops,
            i32::from(self.phase.unwrap_or(0)),
            self.explicit,
            self.lead,
            0,
            blend,
        ]
    }

    /// The first clip's speed (float 3 where it is above 0, else 1.0: 0x007A4390), which its play is made at.
    pub fn speed(&self) -> f32 {
        if self.speed > 0.0 { self.speed } else { 1.0 }
    }

    /// PlayAnimation (0x007A449F) divides the integer clip length by the play speed
    /// and truncates before the runner or placement uses the result.
    fn scaled_ms(&self, seconds: f32) -> i32 {
        (crate::ai::ai_slice::ms_of(seconds) / self.speed()) as i32
    }

    /// Part of `SubAction::Write` (0x00743C70). Update only the slots read by PlayAnimation (0x007A4390).
    pub(crate) fn encode_play(&self, data: &mut crate::game::data_arrays::DataArrays) {
        let ints = self.saved_ints(0);
        for i in [0, 2, 3, 4, 5, 7] {
            data.set_int(i, ints[i]);
        }
        let placement = self.placement.unwrap_or(crate::game::sync::Placement {
            position: None,
            facing: None,
            percentage: 0.0,
        });
        data.set_float(1, placement.percentage);
        data.set_float(2, placement.facing.unwrap_or(0.0));
        data.set_float(3, self.speed);
        data.set_flag(0, i32::from(self.phase.is_some()));
        data.set_flag(1, i32::from(placement.position.is_some()));
        data.set_flag(2, i32::from(placement.facing.is_some()));
        data.set_flag(4, i32::from(self.next));
        data.set_flag(5, i32::from(self.counted_out));
        data.set_vector(1, placement.position.unwrap_or_default());
    }

    /// Part of `SubAction::Read` (0x00744FC0). Resume the saved phase without playing the opening clip again.
    pub(crate) fn decode_play(data: &crate::game::data_arrays::DataArrays) -> Self {
        let int = |i: usize| data.ints().get(i).copied().unwrap_or(0);
        let flag = |i: usize| data.is_flag_set(i);
        let float = |i: usize| data.floats().get(i).copied().unwrap_or(0.0);
        let placed = flag(1) || flag(2);
        Self {
            animation: int(0),
            loops: int(2),
            next: flag(4),
            blend_in: int(7) != BLEND_CODE_INSTANT,
            follow_on: int(7) == BLOCK_BLEND_FOLLOW_ON,
            explicit: int(4),
            lead: int(5),
            phase: flag(0).then(|| int(3).clamp(0, 2) as u8),
            counted_out: flag(5),
            placement: placed.then(|| crate::game::sync::Placement {
                position: flag(1).then(|| data.vectors().get(1).copied().unwrap_or_default()),
                facing: flag(2).then(|| float(2)),
                percentage: float(1),
            }),
            speed: float(3),
        }
    }

    /// One step (`CSSubActionHandler::PlayAnimation` 0x007A4390), at the command's start and each time the last one's
    /// time is up, on the creature `rows` tells of. The set-up times the clip by its `AnimationLength` with play next
    /// (flag 4, or an explicit next) and by its `AnimationStepLength` without (0x007A444E); a loop
    /// (`IsAnimationLooping`, 0x007A44D0) by that times nLoops. At a one-shot's end a deactivation pending (+0x421,
    /// 0x007A478B) ends the command with 1, nothing taken up; the next clip's lead is cleared as it is taken up
    /// (`SetInteger(5, 0)`, 0x007A46FF and 0x007A47F2); a loop's exit is timed by its `AnimationStepLength`
    /// (0x007A4723).
    ///
    /// Every length the exe times by is whole milliseconds (`AnimationLength` 0x00694E50 and `AnimationStepLength`
    /// 0x006957A0 add up `AnimClip::GetLengthMs` 0x00A38ED0, the clip's seconds times 1000 truncated), and a loop's
    /// time is that integer times nLoops: a clip of 35 frames at 30 a second is 1166 ms, three loops of it 3498. So
    /// each row's seconds are cut to whole milliseconds ([`whole_ms`]) before anything is multiplied or added, and the
    /// answer's seconds are whole milliseconds over 1000.
    pub fn step(&mut self, data: &dyn Data, rows: &PlayRows) -> AnimationStep {
        // GetAnimNameOrEmpty (0x005CB810): a row with no name is no row.
        let has_row = |a: i32| a != 0 && !crate::animation::rows::name_or_empty(data, a).is_empty();
        let looping = rows.loops;
        let length = rows.length;
        let transition = |a: i32| anim_base::transition_to(data, a);
        if !has_row(self.animation) {
            return AnimationStep::End {
                status: INVALID_DATA,
                first: None,
            };
        }
        let next = self.next || self.explicit != 0;
        let mut first = None;
        let mut own_transition = None;
        if self.phase.is_none() {
            if self.explicit != 0 {
                let own = transition(self.animation);
                if self.explicit != own {
                    self.lead = self.lead.max(100);
                }
                own_transition = Some(own);
            }
            let own = if next {
                length(self.animation)
            } else {
                (rows.step_length)(self.animation)
            };
            let length_ms = self.scaled_ms(own);
            let own = length_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
            let (phase, seconds) = if looping(self.animation) {
                (1, own * self.loops as f32)
            } else {
                (0, own)
            };
            self.phase = Some(phase);
            // Data int 7 (0x007A4566) chooses the first clip's blend.
            let blend = if !self.blend_in {
                Blend::Instant
            } else if self.follow_on {
                Blend::TRANSITION
            } else {
                Blend::DEFAULT
            };
            first = Some(FirstClip {
                row: self.animation,
                blend,
                length_ms,
            });
            let wake = self.wake(seconds);
            if wake > 0.0 {
                return AnimationStep::Run {
                    first,
                    play: None,
                    seconds: wake,
                    blend,
                };
            }
        }
        let mut start_clip = true;
        let (phase, seconds, blend) = match self.phase {
            // A one-shot's end with the object's deactivation pending: 1, nothing taken up (0x007A4792 to 0x007A488A).
            Some(0) if rows.deactivating => {
                return AnimationStep::End {
                    status: SUCCESSFUL,
                    first,
                };
            }
            Some(0) if next => {
                let own = own_transition.unwrap_or_else(|| transition(self.animation));
                let t = if self.explicit != 0 { self.explicit } else { own };
                let blend = if self.lead > 0 {
                    Blend::Rate(1000.0 / self.lead as f32)
                } else if t != own {
                    Blend::Instant
                } else {
                    // Done starts the ordinary successor (0x00696CEB). The command
                    // times that row but only plays an early or different one (0x007A47CB).
                    start_clip = false;
                    Blend::TRANSITION
                };
                self.animation = t;
                self.lead = 0;
                // `AnimationLength(next)`, then `length * count` for a loop (0x007A47FA).
                let own = whole_ms(length(t));
                if looping(t) {
                    (1, seconds_of(own.wrapping_mul(self.loops)), blend)
                } else {
                    (2, seconds_of(own), blend)
                }
            }
            Some(1) if self.loops < 0 => {
                return AnimationStep::End { status: LOOPING, first };
            }
            Some(1) if next => {
                self.lead = 0;
                self.animation = own_transition.unwrap_or_else(|| transition(self.animation));
                // `AnimationStepLength(target)` (0x007A4723).
                let exit = whole_ms((rows.step_length)(self.animation));
                (2, seconds_of(exit), Blend::ExitClip)
            }
            _ => {
                return AnimationStep::End {
                    status: SUCCESSFUL,
                    first,
                };
            }
        };
        self.phase = Some(phase);
        AnimationStep::Run {
            first,
            play: (start_clip && self.animation != 0).then_some(self.animation),
            seconds: self.wake(seconds),
            blend,
        }
    }
}

/// A row's length as the exe holds it, whole milliseconds (`AnimClip::GetLengthMs` 0x00A38ED0 under
/// `AnimBase::GetNodeLengthById` 0x00A5F7A0: the seconds times the double 1000.0, truncated), by
/// [`crate::ai::ai_slice::ms_of`]. A length the host already answers in whole milliseconds comes back as it is.
fn whole_ms(seconds: f32) -> i32 {
    crate::ai::ai_slice::ms_of(seconds) as i32
}

/// The seconds a step's answer carries for a time of whole milliseconds (the sub-action's +0x14 is milliseconds).
fn seconds_of(ms: i32) -> f32 {
    ms as f32 / crate::ai::ai_slice::MS_PER_SECOND
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TableRows;

    /// A one-shot whose TransitionTo is [`HOLD`], and [`HOLD`]'s own, [`LEAVE`].
    const ENTER: i32 = 10;
    const HOLD: i32 = 11;
    const LEAVE: i32 = 12;
    /// A clip of 35 frames at 30 a second: 1.1666666 s, which `GetLengthMs` makes 1166 ms.
    const FRAMES_35: f32 = 35.0 / 30.0;
    /// A clip of 20 frames at 30 a second: 0.6666667 s, 666 ms.
    const FRAMES_20: f32 = 20.0 / 30.0;

    fn chain() -> TableRows {
        TableRows::default()
            .text(anim_base::ID, "AnimName", ENTER, "enter")
            .text(anim_base::ID, "AnimName", HOLD, "hold")
            .text(anim_base::ID, "AnimName", LEAVE, "leave")
            .int(anim_base::ID, "TransitionTo", ENTER, HOLD)
            .int(anim_base::ID, "TransitionTo", HOLD, LEAVE)
    }

    /// A play of [`ENTER`] with play next and `loops`, past its set-up: at its one-shot's end.
    fn at_the_one_shots_end(loops: i32) -> PlayingAnimation {
        let mut p = PlayingAnimation::new(&CommandData {
            ints: vec![ENTER, loops, 1, 1],
            ..Default::default()
        });
        p.phase = Some(0);
        p
    }

    /// The whole milliseconds a step's answer runs for, as the runner takes them.
    fn run_ms(step: AnimationStep) -> i32 {
        let AnimationStep::Run { seconds, .. } = step else {
            panic!("the step runs: {step:?}");
        };
        (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32
    }

    /// `PlayAnimation` (0x007A4390) at a one-shot's end with play next: the next clip is timed by `AnimationLength`,
    /// whole milliseconds (`GetLengthMs` 0x00A38ED0 truncates), and a looping one by that integer times nLoops
    /// (0x007A47FA). Three loops of a 35-frame clip are 3 x 1166 = 3498 ms, not the 3500 of the seconds multiplied
    /// first; a clip that does not loop runs its 1166 ms once, not 1167.
    #[test]
    fn play_animation_0x007a4390_cuts_the_next_clip_to_whole_ms_before_its_loops() {
        let data = chain();
        let length = |_: i32| FRAMES_35;
        for (target_loops, loops, ms) in [(true, 3, 3498), (true, 1, 1166), (false, 3, 1166)] {
            let mut p = at_the_one_shots_end(loops);
            let step = p.step(
                &data,
                &PlayRows {
                    length: &length,
                    step_length: &length,
                    loops: &|row| target_loops && row == HOLD,
                    deactivating: false,
                },
            );
            assert_eq!(p.animation, HOLD);
            assert_eq!(p.phase(), Some(if target_loops { 1 } else { 2 }));
            assert_eq!(run_ms(step), ms, "looping {target_loops}, {loops} loops");
        }
    }

    /// `PlayAnimation` (0x007A4390) at a loop's end with play next: the exit clip is timed by `AnimationStepLength`
    /// (0x007A4723), whole milliseconds: a 20-frame clip's 666, not 667.
    #[test]
    fn play_animation_0x007a4390_times_a_loops_exit_in_whole_ms() {
        let data = chain();
        let mut p = at_the_one_shots_end(2);
        p.animation = HOLD;
        p.phase = Some(1);
        let step = p.step(
            &data,
            &PlayRows {
                length: &|_| FRAMES_35,
                step_length: &|_| FRAMES_20,
                loops: &|row| row == HOLD,
                deactivating: false,
            },
        );
        assert_eq!((p.animation, p.phase()), (LEAVE, Some(2)));
        assert_eq!(run_ms(step), 666);
    }

    /// A step length the host answers in whole milliseconds as seconds (`ms_seconds`) is the same milliseconds after
    /// the cut: nothing is lost of a length that was whole already. A row the trees lack is -1 s, the -1000 ms
    /// `GetNodeLengthByName` (0x00A5EE50) answers.
    #[test]
    fn whole_ms_keeps_a_length_already_whole() {
        for ms in [1, 33, 250, 251, 253, 666, 1166, 3498, 59_999, 250_001] {
            assert_eq!(whole_ms(crate::ai::movement::ms_seconds(ms)), ms);
        }
        assert_eq!(whole_ms(FRAMES_35), 1166);
        assert_eq!(whole_ms(FRAMES_20), 666);
        assert_eq!(whole_ms(crate::animation::trees::NO_CLIP_LENGTH), -1000);
    }
}
