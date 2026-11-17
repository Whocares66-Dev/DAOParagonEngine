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

/// What `CSSubActionHandler::PlayAnimation` (0x007A4390) asks of the creature it runs on, the host's answers.
pub struct PlayRows<'a> {
    /// `CCCreature::AnimationLength` (0x00694E50) of a row, seconds: the clip's own node.
    pub length: &'a dyn Fn(i32) -> f32,
    /// `CCCreature::AnimationStepLength` (0x006957A0) of a row, seconds: the clip and what it runs on into up to its first loop.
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
/// Departure: the exe leaves a one-shot's TransitionTo to its animation player, where here the host is asked to play it at
/// the player's 3.0. A play another command's start adds ([`PlayingAnimation::added_by_start`], a deathblow's cast)
/// carries its clip's placement (flags 1 and 2, floats 1 and 2, vector 1) and flag 5, the controller interaction count,
/// which the step's driver carries out (`carry_out/step/play_animation.rs`). Not modelled: the speed (float 3), flag 3's
/// cut, flag 6 (the play skipped for the clip already playing) and int 6, which neither `Commands::PlayAnimationStart`
/// (0x00744870) nor the deathblow's start sets. For a command's own play the set-up still calls `ApplyAnimationPlacement`
/// (0x007A3370, at 0x007A460D) with an empty placement: no target is set, and only the root motion's end time is stored,
/// 101 ms (float 1 of 0 times the length, raised to 0x65), which nothing reads with no target to ease to; it is not kept
/// here.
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
    /// Flag 5: the creature's movement controller is counted out of the others' way from the first run until the play's
    /// time is out (0x007A462F, 0x007A467E).
    counted_out: bool,
    /// The first clip's placement (the sub-action's flags 1 and 2, floats 1 and 2 and vector 1, read at 0x007A4590).
    placement: Option<crate::game::sync::Placement>,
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

/// The data's int 7 that plays the first clip at once, bBlendIn FALSE (the constructor's int 7 = 2, 0x0066FC20; the
/// rate -1.0 at 0x007A4566).
pub const BLEND_CODE_INSTANT: i32 = 2;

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
            counted_out: false,
            placement: None,
        }
    }

    /// The play another command's start adds for one of its clips (`CCObject::AddPlayAnimationSubAction` 0x007A5FC0, as
    /// `Commands::DeathblowStart` 0x00745E10 calls it for its cast): the row once at the default blend, with no next clip.
    /// `placement` is the clip's, as the adding worked it out (`ComputeClipPlacement` 0x007A5A30); with `counted_out`
    /// (flag 5) the creature's movement controller is out of the others' way while the play lasts.
    pub fn added_by_start(animation: i32, placement: Option<crate::game::sync::Placement>, counted_out: bool) -> Self {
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
        }
    }

    /// Whether the creature's movement controller is still counted out for this play (its flag 5).
    pub fn counted_out(&self) -> bool {
        self.counted_out
    }

    /// The controller counted in again: flag 5 cleared (`SetFlag(5, 0)` at 0x007A4690).
    pub fn count_in(&mut self) {
        self.counted_out = false;
    }

    /// The first clip's placement, where the play was added with one.
    pub fn placement(&self) -> Option<crate::game::sync::Placement> {
        self.placement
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

    /// The lead in ms the sub-action's data holds now (its int 5): the command's, at least 100 for an explicit next that is
    /// not the TransitionTo once set up (0x007A4530), and 0 once a step's end has taken up the next clip (0x007A46FF, 0x007A47F2).
    pub fn lead(&self) -> i32 {
        self.lead
    }

    /// The play as its sub-action's data holds it, which a save writes (`SubAction::Write` 0x00743C70): the animation
    /// now playing (int 0), nLoops (int 2), the phase (int 3), the explicit next and the lead (ints 4 and 5), the first
    /// clip's blend (int 7: 1 the 3.0 fade, 2 at once); the placement's share and yaw (floats 1 and 2) and place (vector
    /// 1); flag 0 the set-up done, flags 1 and 2 the placement's place and yaw given, flag 4 play next, flag 5 the
    /// controller counted out. These are the indices `CSSubActionHandler::PlayAnimation` (0x007A4390) reads them from and
    /// `Commands::PlayAnimationStart` (0x00744870) copies a command's into.
    pub fn write(&self, record: &mut crate::game::commands::Subaction) {
        let blend = if !self.blend_in {
            BLEND_CODE_INSTANT
        } else if self.follow_on {
            BLOCK_BLEND_FOLLOW_ON
        } else {
            0
        };
        record.ints = vec![
            self.animation,
            0,
            self.loops,
            i32::from(self.phase.unwrap_or(0)),
            self.explicit,
            self.lead,
            0,
            blend,
        ];
        let placement = self.placement.unwrap_or(crate::game::sync::Placement {
            position: None,
            facing: None,
            percentage: 0.0,
        });
        record.floats = vec![0.0, placement.percentage, placement.facing.unwrap_or(0.0), 0.0];
        record.flags = vec![
            self.phase.is_some(),
            placement.position.is_some(),
            placement.facing.is_some(),
            false,
            self.next,
            self.counted_out,
        ];
        record.vectors = vec![crate::math::Vec3::ZERO, placement.position.unwrap_or_default()];
    }

    /// The play a save's record holds ([`Self::write`]'s indices; `CurrentActionQueue::Read` 0x00747100 puts it back as
    /// written): set up where its flag 0 is, at the animation and the phase the record names.
    pub fn read(record: &crate::game::commands::Subaction) -> Self {
        let int = |i: usize| record.ints.get(i).copied().unwrap_or(0);
        let flag = |i: usize| record.flags.get(i).copied().unwrap_or(false);
        let float = |i: usize| record.floats.get(i).copied().unwrap_or(0.0);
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
                position: flag(1).then(|| record.vectors.get(1).copied().unwrap_or_default()),
                facing: flag(2).then(|| float(2)),
                percentage: float(1),
            }),
        }
    }

    /// One step (`CSSubActionHandler::PlayAnimation` 0x007A4390), at the command's start and each time the last one's time is
    /// up, on the creature `rows` tells of. The set-up times the clip by its `AnimationLength` with play next (flag 4, or an
    /// explicit next) and by its `AnimationStepLength` without (0x007A444E); a loop (`IsAnimationLooping`, 0x007A44D0) by that
    /// times nLoops. At a one-shot's end a deactivation pending (+0x421, 0x007A478B) ends the command with 1, nothing taken up;
    /// the next clip's lead is cleared as it is taken up (`SetInteger(5, 0)`, 0x007A46FF and 0x007A47F2); a loop's exit is
    /// timed by its `AnimationStepLength` (0x007A4723).
    pub fn step(&mut self, data: &dyn crate::world::game::Data, rows: &PlayRows) -> AnimationStep {
        // GetAnimNameOrEmpty (0x005CB810): a row with no name is no row.
        let has_row = |a: i32| a != 0 && !crate::animation::rows::name_or_empty(data, a).is_empty();
        let looping = rows.loops;
        let length = rows.length;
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
            let own = if next {
                length(self.animation)
            } else {
                (rows.step_length)(self.animation)
            };
            let (phase, seconds) = if looping(self.animation) {
                (1, own * self.loops as f32)
            } else {
                (0, own)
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
            // A one-shot's end with the object's deactivation pending: 1, nothing taken up (0x007A4792 to 0x007A488A).
            Some(0) if rows.deactivating => {
                return AnimationStep::End {
                    status: SUCCESSFUL,
                    play,
                    blend: first,
                };
            }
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
                self.lead = 0;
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
                (2, (rows.step_length)(self.animation), Blend::ExitClip)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-shot whose TransitionTo is [`LOOP`].
    const ENTER: i32 = 10;
    /// A loop (Type bit 0) whose TransitionTo, its exit, is [`EXIT`].
    const LOOP: i32 = 11;
    /// A one-shot with no TransitionTo.
    const EXIT: i32 = 12;
    /// A one-shot with no TransitionTo in the table, which a host may say loops.
    const OTHER: i32 = 13;
    /// A row with no AnimName.
    const UNNAMED: i32 = 14;

    /// Each row's `AnimName` is `anim` and its row.
    const ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (TABLE_ANIMATIONS, "Type", LOOP, 1),
            (TABLE_ANIMATIONS, "Type", UNNAMED, 1),
            (TABLE_ANIMATIONS, "Type", ENTER, 0),
            (TABLE_ANIMATIONS, "Type", EXIT, 0),
            (TABLE_ANIMATIONS, "Type", OTHER, 0),
            (TABLE_ANIMATIONS, "TransitionTo", ENTER, LOOP),
            (TABLE_ANIMATIONS, "TransitionTo", LOOP, EXIT),
            (TABLE_ANIMATIONS, "TransitionTo", EXIT, 0),
            (TABLE_ANIMATIONS, "TransitionTo", OTHER, 0),
            (TABLE_ANIMATIONS, "TransitionTo", UNNAMED, 0),
        ],
        strings: &[
            (TABLE_ANIMATIONS, "AnimName", ENTER, "anim10"),
            (TABLE_ANIMATIONS, "AnimName", LOOP, "anim11"),
            (TABLE_ANIMATIONS, "AnimName", EXIT, "anim12"),
            (TABLE_ANIMATIONS, "AnimName", OTHER, "anim13"),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// `AnimationLength` of each row, seconds.
    fn length(row: i32) -> f32 {
        match row {
            ENTER => 1.0,
            LOOP => 2.0,
            EXIT => 0.5,
            OTHER => 3.0,
            _ => 0.0,
        }
    }

    /// `AnimationStepLength` of each row, seconds: unlike [`length`], so the tests tell which is asked.
    fn step_length(row: i32) -> f32 {
        match row {
            ENTER => 1.5,
            LOOP => 2.5,
            EXIT => 0.75,
            OTHER => 3.5,
            _ => 0.0,
        }
    }

    /// The table's loop, what the host's `IsAnimationLooping` answers by default.
    fn table_loops(row: i32) -> bool {
        row == LOOP
    }

    struct Host {
        loops: fn(i32) -> bool,
        step_length: fn(i32) -> f32,
        deactivating: bool,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                loops: table_loops,
                step_length,
                deactivating: false,
            }
        }
    }

    /// A PlayAnimation command of the ints `[animation, nLoops, play next, blend in, explicit next, lead]`.
    fn command(ints: &[i32]) -> CommandData {
        CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ints: ints.to_vec(),
            ..CommandData::default()
        }
    }

    fn play(ints: &[i32]) -> PlayingAnimation {
        PlayingAnimation::new(&command(ints))
    }

    fn step(p: &mut PlayingAnimation, host: &Host) -> AnimationStep {
        p.step(
            &ROWS,
            &PlayRows {
                length: &length,
                step_length: &host.step_length,
                loops: &host.loops,
                deactivating: host.deactivating,
            },
        )
    }

    /// The step's run: the clip asked, its seconds and its blend.
    fn run(s: AnimationStep) -> (Option<i32>, f32, Blend) {
        match s {
            AnimationStep::Run { play, seconds, blend } => (play, seconds, blend),
            AnimationStep::End { .. } => panic!("the step ends: {s:?}"),
        }
    }

    /// The step's end: its status and the clip asked in it.
    fn end(s: AnimationStep) -> (i32, Option<i32>) {
        match s {
            AnimationStep::End { status, play, .. } => (status, play),
            AnimationStep::Run { .. } => panic!("the step goes on: {s:?}"),
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    /// 0x007A43C8 and 0x007A43D9: an animation 0, or a row with no AnimName (`HasAnimName` 0x005CAAF0), answers -3 at the
    /// head of the step, before the set-up: no clip, no walk dropped.
    #[test]
    fn play_animation_0x007a4390_no_row_answers_invalid_data_before_the_set_up() {
        for row in [0, UNNAMED] {
            let mut p = play(&[row, 1, 1, 1]);
            let s = step(&mut p, &Host::default());
            assert!(!p.drops_walk(&s));
            assert_eq!(end(s), (INVALID_DATA, None));
            assert_eq!(p.phase(), None, "no set-up done");
        }
    }

    /// 0x007A444E: the set-up times a clip with no play next by its `AnimationStepLength` (0x007A4457), one with flag 4 or an
    /// explicit next by its `AnimationLength` (0x007A446B).
    #[test]
    fn play_animation_0x007a4390_set_up_times_by_step_length_without_play_next() {
        assert_eq!(
            run(step(&mut play(&[ENTER, 1, 0, 1]), &Host::default())).1,
            step_length(ENTER)
        );
        assert_eq!(
            run(step(&mut play(&[ENTER, 1, 1, 1]), &Host::default())).1,
            length(ENTER)
        );
        // An explicit next that is the TransitionTo: play next, the lead left at 0.
        assert_eq!(
            run(step(&mut play(&[ENTER, 1, 0, 1, LOOP, 0]), &Host::default())).1,
            length(ENTER)
        );
    }

    /// 0x007A44D0: a clip that loops on the creature (`IsAnimationLooping`, the host's, not the table's Type bit) is phase 1
    /// timed by nLoops lengths (IMUL at 0x007A44F1); a one-shot is phase 0, its length stored once (0x007A44DC), whatever its nLoops.
    #[test]
    fn play_animation_0x007a4390_set_up_times_a_loop_by_n_loops() {
        let mut p = play(&[LOOP, 3, 0, 1]);
        assert!(near(run(step(&mut p, &Host::default())).1, 3.0 * step_length(LOOP)));
        assert_eq!(p.phase(), Some(1));
        let mut p = play(&[ENTER, 5, 0, 1]);
        assert_eq!(run(step(&mut p, &Host::default())).1, step_length(ENTER));
        assert_eq!(p.phase(), Some(0));
        // The table's one-shot whose clip on the creature loops.
        let host = Host {
            loops: |r| r == OTHER,
            ..Host::default()
        };
        let mut p = play(&[OTHER, 2, 0, 1]);
        assert!(near(run(step(&mut p, &host)).1, 2.0 * step_length(OTHER)));
        assert_eq!(p.phase(), Some(1));
    }

    /// 0x007A450A to 0x007A4535: an explicit next that is not the TransitionTo raises the lead to 100 ms at least, the step
    /// ending that much before the clip; one that is the TransitionTo leaves it.
    #[test]
    fn play_animation_0x007a4390_set_up_raises_an_explicit_nexts_lead_to_100() {
        let mut p = play(&[ENTER, 1, 0, 1, OTHER, 0]);
        assert!(near(run(step(&mut p, &Host::default())).1, length(ENTER) - 0.1));
        assert_eq!(p.lead(), 100);
        let mut p = play(&[ENTER, 1, 0, 1, OTHER, 400]);
        assert!(near(run(step(&mut p, &Host::default())).1, length(ENTER) - 0.4));
        assert_eq!(p.lead(), 400);
        let mut p = play(&[ENTER, 1, 0, 1, LOOP, 0]);
        run(step(&mut p, &Host::default()));
        assert_eq!(p.lead(), 0);
    }

    /// 0x007A4558 to 0x007A45AA: the set-up's play at 2.5, at 3.0 for the data's int 7 of 1, at once for 2 (bBlendIn
    /// FALSE); the walk dropped by the set-up only (0x007A4636), flag 0 set after it.
    #[test]
    fn play_animation_0x007a4390_set_up_plays_at_its_blend_and_drops_the_walk() {
        let mut p = play(&[ENTER, 1, 0, 1]);
        let before = p.clone();
        let s = step(&mut p, &Host::default());
        assert!(before.drops_walk(&s));
        assert_eq!(run(s), (Some(ENTER), step_length(ENTER), Blend::DEFAULT));
        let s = step(&mut p, &Host::default());
        assert!(!p.drops_walk(&s), "flag 0 set");
        assert_eq!(
            run(step(&mut play(&[ENTER, 1, 0, 0]), &Host::default())).2,
            Blend::Instant
        );
        let mut block = PlayingAnimation::new(&CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ints: block_ints(ENTER, 0, BLOCK_BLEND_FOLLOW_ON),
            ..CommandData::default()
        });
        assert_eq!(run(step(&mut block, &Host::default())).2, Blend::TRANSITION);
    }

    /// 0x007A46B4: the step goes on (0) while the time left is above the lead; a time of 0 or less, or one within the lead,
    /// reaches the clip's end in the set-up's own step.
    #[test]
    fn play_animation_0x007a4390_a_time_within_the_lead_ends_in_the_same_step() {
        let host = Host {
            step_length: |_| 0.0,
            ..Host::default()
        };
        assert_eq!(
            end(step(&mut play(&[ENTER, 1, 0, 1]), &host)),
            (SUCCESSFUL, Some(ENTER))
        );
        let mut p = play(&[ENTER, 1, 1, 1, 0, 400]);
        assert!(near(run(step(&mut p, &Host::default())).1, length(ENTER) - 0.4));
        // A lead past the clip: the next clip taken up in the set-up's step.
        let mut p = play(&[ENTER, 1, 1, 1, 0, 2000]);
        assert_eq!(run(step(&mut p, &Host::default())).0, Some(LOOP));
        assert_eq!(p.phase(), Some(1));
    }

    /// 0x007A478B to 0x007A488A: a one-shot's end with a deactivation pending (+0x421) answers 1, its next not taken up.
    #[test]
    fn play_animation_0x007a4390_a_pending_deactivation_ends_a_one_shot() {
        let mut p = play(&[ENTER, 1, 1, 1]);
        run(step(&mut p, &Host::default()));
        let host = Host {
            deactivating: true,
            ..Host::default()
        };
        assert_eq!(end(step(&mut p, &host)), (SUCCESSFUL, None));
        assert_eq!(p.animation, ENTER);
    }

    /// 0x007A47B8, 0x007A4815: a one-shot's end with no play next answers 1, nothing played.
    #[test]
    fn play_animation_0x007a4390_a_one_shot_without_play_next_ends_with_1() {
        let mut p = play(&[ENTER, 1, 0, 1]);
        run(step(&mut p, &Host::default()));
        assert_eq!(end(step(&mut p, &Host::default())), (SUCCESSFUL, None));
    }

    /// 0x007A47A9 to 0x007A47F8: a one-shot's end with play next takes up the explicit next, else the TransitionTo, at 1000 /
    /// the lead where there is one, and clears the lead.
    #[test]
    fn play_animation_0x007a4390_a_one_shot_takes_up_its_next_and_clears_the_lead() {
        let mut p = play(&[ENTER, 1, 1, 1, 0, 400]);
        run(step(&mut p, &Host::default()));
        let (next, seconds, blend) = run(step(&mut p, &Host::default()));
        assert_eq!((next, blend), (Some(LOOP), Blend::Rate(2.5)));
        assert_eq!(p.lead(), 0);
        assert_eq!(
            seconds,
            length(LOOP),
            "the next clip's time not cut by the cleared lead"
        );
        let mut p = play(&[ENTER, 1, 0, 1, OTHER, 0]);
        run(step(&mut p, &Host::default()));
        let (next, _, blend) = run(step(&mut p, &Host::default()));
        assert_eq!((next, blend), (Some(OTHER), Blend::Rate(10.0)));
        assert_eq!(p.lead(), 0);
    }

    /// 0x007A481E to 0x007A4878: a next clip that loops is phase 1, nLoops of its `AnimationLength`; one that does not, phase
    /// 2, its `AnimationLength` once; the step goes on.
    #[test]
    fn play_animation_0x007a4390_the_next_clip_is_phase_1_or_2_by_its_loop() {
        let mut p = play(&[ENTER, 2, 1, 1]);
        run(step(&mut p, &Host::default()));
        assert_eq!(run(step(&mut p, &Host::default())).1, 2.0 * length(LOOP));
        assert_eq!(p.phase(), Some(1));
        let mut p = play(&[ENTER, 2, 0, 1, OTHER, 0]);
        run(step(&mut p, &Host::default()));
        assert_eq!(run(step(&mut p, &Host::default())).1, length(OTHER));
        assert_eq!(p.phase(), Some(2));
    }

    /// 0x007A46FD: a loop's end with nLoops below 0 answers 2, COMMAND_LOOPING, the loop left playing.
    #[test]
    fn play_animation_0x007a4390_a_loop_with_n_loops_below_0_answers_looping() {
        assert_eq!(
            end(step(&mut play(&[LOOP, -1, 1, 1]), &Host::default())),
            (LOOPING, Some(LOOP))
        );
        let mut p = play(&[ENTER, -1, 1, 1]);
        run(step(&mut p, &Host::default()));
        run(step(&mut p, &Host::default()));
        assert_eq!(end(step(&mut p, &Host::default())), (LOOPING, None));
    }

    /// 0x007A470F: a loop's end with nLoops 0 or more and no play next answers 1.
    #[test]
    fn play_animation_0x007a4390_a_loop_without_play_next_ends_with_1() {
        let mut p = play(&[LOOP, 2, 0, 1]);
        run(step(&mut p, &Host::default()));
        assert_eq!(end(step(&mut p, &Host::default())), (SUCCESSFUL, None));
    }

    /// 0x007A4711 to 0x007A4769: a loop's end with play next plays its TransitionTo at -2.0, phase 2, timed by that row's
    /// `AnimationStepLength`; the step answers 0 (EAX from [ESP+0x1c], 0).
    #[test]
    fn play_animation_0x007a4390_a_loop_with_play_next_plays_its_exit() {
        let mut p = play(&[LOOP, 1, 1, 1]);
        assert_eq!(run(step(&mut p, &Host::default())).1, length(LOOP));
        assert_eq!(
            run(step(&mut p, &Host::default())),
            (Some(EXIT), step_length(EXIT), Blend::ExitClip)
        );
        assert_eq!(p.phase(), Some(2));
        assert_eq!(p.lead(), 0);
    }

    /// 0x007A46E9: the play-next tail's end (phase 2) answers 1.
    #[test]
    fn play_animation_0x007a4390_the_tail_ends_with_1() {
        let mut p = play(&[LOOP, 1, 1, 1]);
        run(step(&mut p, &Host::default()));
        run(step(&mut p, &Host::default()));
        assert_eq!(end(step(&mut p, &Host::default())), (SUCCESSFUL, None));
    }

    /// 0x007A47AD with 0x007A43C8: a one-shot with play next whose row has no TransitionTo and no explicit next takes up
    /// animation 0, no clip asked, and the step after it answers -3.
    #[test]
    fn play_animation_0x007a4390_a_one_shot_with_no_next_row_takes_up_0_and_fails() {
        let mut p = play(&[EXIT, 1, 1, 1]);
        assert_eq!(run(step(&mut p, &Host::default())).0, Some(EXIT));
        assert_eq!(run(step(&mut p, &Host::default())).0, None);
        assert_eq!(p.animation, 0);
        assert_eq!(end(step(&mut p, &Host::default())), (INVALID_DATA, None));
    }

    /// A load's animation goes on with the lead its record holds (int 5), whatever the command's was: a one-shot saved
    /// with its lead cleared runs its next clip whole, at the TransitionTo's 3.0.
    #[test]
    fn play_animation_0x007a4390_a_resumed_step_keeps_the_records_lead() {
        let record = crate::game::commands::Subaction {
            ints: vec![ENTER, 0, 1, 0, 0, 0, 0, 0],
            flags: vec![true, false, false, false, true],
            ..crate::game::commands::Subaction::default()
        };
        let mut p = PlayingAnimation::read(&record);
        assert_eq!((p.phase(), p.lead()), (Some(0), 0));
        assert_eq!(
            run(step(&mut p, &Host::default())),
            (Some(LOOP), length(LOOP), Blend::TRANSITION)
        );
    }
}
