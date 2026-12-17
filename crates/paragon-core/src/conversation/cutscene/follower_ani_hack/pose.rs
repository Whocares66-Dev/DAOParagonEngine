//! Pose timer, transition crossfading, look-at realign flags, and release animation rows.

use crate::conversation::cutscene::actor_realign::Realign;

/// What `UpdatePoseTransition` (0x007CE490) reads and writes of a conversation participant's record: its +8, the pose
/// its last cut actor had (-1 for none), and its +0xC, the time that actor's pose loop last played at. `AddParticipant`
/// (0x007F19E0), `BindParticipant` (0x007F1E90, on a first bind) and `ReleaseParticipant` (0x007F0790) each make them
/// -1 and 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseRecord {
    pub pose: i32,
    pub time: f32,
}

impl Default for PoseRecord {
    fn default() -> Self {
        Self { pose: -1, time: 0.0 }
    }
}

/// The pose loop's rate a stripped follower plays its idle at: `ApplyFollowerAniHack` (0x007E33C0) stores 1.0 at +0x4D4
/// (0x007E368A), whatever the file's `CutsceneActorPoseSpeed`.
pub(super) const HACKED_POSE_RATE: f32 = 1.0;

/// An actor's pose machinery (`EC::Cutscene::Actor` +0x450 to +0x4D8): the pose it holds, the one before, and the
/// timing of the three clips `UpdateFollowerAniHack` (0x007D6140) plays: the entering clip `pose_<previous>` (+0x494),
/// the transition clip `transition_<previous>_<pose>` (+0x4B0) and the pose loop `pose_<pose>` (+0x478), or a stripped
/// follower's idle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseTimer {
    /// +0x454: its pose (`CutsceneActorPose`, 5211); None for -1.
    pub pose: Option<i32>,
    /// +0x458: the pose before (`CutsceneActorPreviousPose`, 5219, or the participant's); None for -1.
    pub previous: Option<i32>,
    /// +0x4D8: when the transition begins (`CutsceneActorTransitionDelay`, 5218), 0 where there is none.
    pub start: f32,
    /// +0x4D0: the transition clip's length, 0 until `UpdateFollowerAniHack` takes it from the clip (0x007D61CC).
    pub length: f32,
    /// +0x4D4: the loop's rate (`CutsceneActorPoseSpeed`, 5212).
    pub rate: f32,
    /// +0x4CC: where the loop's time begins: the participant's last loop time, so a creature's pose runs on from line
    /// to line.
    pub offset: f32,
    /// The entering clip is named (+0x494's size, +0x4A8, not 0).
    pub entering: bool,
    /// The transition clip is named (+0x4B0's size, +0x4C4, not 0).
    pub transition: bool,
    /// +0x4DF: `ApplyFollowerAniHack` stripped the actor ([`Self::strip`]).
    pub stripped: bool,
}

impl PoseTimer {
    /// As `EC::Cutscene::Actor::Actor` (0x007DFC60) reads them: the pose (0x007E0272), its rate (0x007E0291), the
    /// transition's start (0x007E02F7) and the pose before (0x007E032A); the offset and length 0 (0x007DFEA0,
    /// 0x007DFEAD), no clip named but the loop.
    pub fn constructed(pose: Option<i32>, previous: Option<i32>, start: f32, rate: f32) -> Self {
        Self {
            pose,
            previous,
            start,
            rate,
            ..Self::default()
        }
    }

    /// Part of `ApplyFollowerAniHack` (0x007E33C0) for an actor it strips: no pose and none before (0x007E360C,
    /// 0x007E3612), the entering and transition clips' names emptied (0x007E366B, 0x007E367B), the length and start 0
    /// (0x007E3682, 0x007E3690) and the rate [`HACKED_POSE_RATE`]; its loop is the entry's idle. It also sets +0x4DF
    /// (0x007E345C), which leaves the bind's transition out ([`Self::update_pose_transition`]).
    pub fn strip(&mut self) {
        *self = Self {
            rate: HACKED_POSE_RATE,
            offset: self.offset,
            stripped: true,
            ..Self::default()
        };
    }

    /// `UpdatePoseTransition` (0x007CE490), at the end of `Actor::Bind` (0x007E3CF4): the transition clip's name
    /// emptied (0x007CE4A2); with a participant `record`, the pose before is the record's where it has one
    /// (0x007CE4BC), the record takes this actor's pose (0x007CE4CB) and the loop's offset is the record's time
    /// (0x007CE4CE). Then, unless `ApplyFollowerAniHack` stripped the actor (+0x4DF, 0x007CE4E4), the length is 0
    /// (0x007CE4F1), and with no pose before or the same one the transition's start is 0 (0x007CE4F9, 0x007CE549); with
    /// another, the entering and transition clips are named (0x007CE51B, 0x007CE534) and the record's time is 0
    /// (0x007CE542), so the next line's loop starts afresh.
    pub fn update_pose_transition(&mut self, mut record: Option<&mut PoseRecord>) {
        self.transition = false;
        if let Some(r) = record.as_deref_mut() {
            if r.pose != -1 {
                self.previous = Some(r.pose);
            }
            r.pose = self.pose.unwrap_or(-1);
            self.offset = r.time;
        }
        if self.stripped {
            return;
        }
        self.length = 0.0;
        if self.previous.is_none() || self.pose == self.previous {
            self.start = 0.0;
        } else {
            self.entering = true;
            self.transition = true;
            if let Some(r) = record {
                r.time = 0.0;
            }
        }
    }

    /// The entering clip's name (`pose_%d` of the pose before, 0x007CE51B), where it is named.
    pub fn entering_clip(&self) -> Option<String> {
        self.entering.then(|| format!("pose_{}", self.previous.unwrap_or(-1)))
    }

    /// The transition clip's name (`transition_%d_%d` of the pose before and the pose, 0x007CE534), where it is named.
    pub fn transition_clip(&self) -> Option<String> {
        self.transition
            .then(|| format!("transition_{}_{}", self.previous.unwrap_or(-1), self.pose.unwrap_or(-1)))
    }
}

/// What `Actor::UpdateFollowerAniHack` (0x007D6140) plays in a frame for an actor with a pose (+0x450): each clip's
/// `(weight, time)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoseStep {
    /// Before the transition begins (an entering clip is named and `t < start`, 0x007D6282-0x007D6297): the entering
    /// clip.
    Before { enter: (f32, f32) },
    /// While the transition clip runs: the entering clip fading out over its first half second (none past it, when it
    /// is removed, 0x007D63C2) and the transition clip fading in, at its own time since the start.
    Crossfade {
        enter: Option<(f32, f32)>,
        transition: (f32, f32),
    },
    /// The transition has run its length, or there is none: the entering and transition clips removed (0x007D6436,
    /// 0x007D6445) and the loop played.
    Idle { idle: (f32, f32) },
}

/// The fade's length in seconds: the entering clip is weighted down by twice the time since the start (`FADD`
/// 0x007D6347) and removed once that time passes 0.5 (the float at 0x00AE7104, `FCOM` 0x007D6336).
const POSE_FADE: f32 = 0.5;

/// The clips' weights and times (`UpdateFollowerAniHack` 0x007D6140): `blend` (+0x4E4) is the share of the pose the
/// cut's other animations take, each clip weighted from what is left, clamped at 0. The loop's time is `((t - length) -
/// start) * rate + offset` (0x007D64CB-0x007D64E7), the offset 0 once an entering clip is named (0x007D6460); the
/// entering clip plays at `t + offset` (0x007D6299, 0x007D638D), the transition clip at `t - start` (0x007D631C).
///
/// Not ported: for an actor whose creature has an entry in table 289 (+0x4E0, set by `ApplyFollowerAniHack` 0x007E33C0
/// when the entry is found) the loop's branch also weighs the entity's own roots against the cut's tree, root 1 at `1 -
/// min(blend, 1)` and the cut's tree at `min(blend, 1)` (`AnimBase::SetRootWeightById`, the entity's slot 35:
/// 0x007D652C-0x007D65F2). Paragon plays the cut's clips on the creature's one graph, stopping what it played when the
/// cut prepares it, so it has no second root to weigh (#516).
pub fn follower_pose_step(t: f32, timer: &PoseTimer, blend: f32) -> PoseStep {
    let rest = (1.0 - blend).max(0.0);
    if timer.entering && t < timer.start {
        return PoseStep::Before {
            enter: (rest, t + timer.offset),
        };
    }
    if timer.start + timer.length <= t || !timer.transition {
        let offset = if timer.entering { 0.0 } else { timer.offset };
        return PoseStep::Idle {
            idle: (rest, ((t - timer.length) - timer.start) * timer.rate + offset),
        };
    }
    let d = t - timer.start;
    // `d < 0.5 == (d == 0.5)` holds only past 0.5 (or for NaN): the entering clip is removed.
    let (enter, fade) = if (d < POSE_FADE) == (d == POSE_FADE) {
        (None, 1.0)
    } else {
        let fade = d + d;
        (Some(((rest * (1.0 - fade)).max(0.0), t + timer.offset)), fade)
    };
    PoseStep::Crossfade {
        enter,
        transition: ((rest * fade).max(0.0), d),
    }
}

/// The look-at flags `UpdateFollowerAniHack` (0x007D6140) leaves for the crossing of category 20 after it: once the
/// transition is over (or there is none), +0x15E and +0x161 say whether the loop is played for the first time
/// (0x007D6479, 0x007D647F), and that first time, with no transition named and another pose before, an actor with a
/// look-at is reset to neutral and +0x15F set (0x007D6485-0x007D64C4); while the transition runs, +0x15E is set
/// (0x007D6418). Answers whether the look-at is reset. `loop_begun` is +0x4DC, which the loop's first play sets
/// (`PlayOrUpdateAnimation` 0x007CE330).
pub fn follower_realign(t: f32, timer: &PoseTimer, loop_begun: bool, has_look_at: bool, realign: &mut Realign) -> bool {
    if timer.entering && t < timer.start {
        return false;
    }
    if timer.start + timer.length <= t || !timer.transition {
        let first = !loop_begun;
        realign.offset = first;
        realign.start = first;
        let reset = first && !timer.transition && timer.pose != timer.previous && has_look_at;
        if reset {
            realign.skip_test = true;
        }
        return reset;
    }
    realign.offset = true;
    false
}

/// The rows a release (`Conversation::ReleaseLookAt` 0x007F2800,
/// [`crate::conversation::scene_objects::release_look_at`]) has the creature play, in order: its current row applied
/// again at once (`ReapplyCurrentAnimation` 0x00A5FDA0: the pause where the release made it current, else the row it
/// had, `before` where known, else `now`, the row it plays now), then the row `ReplayEffectAnimation` asks.
pub fn release_rows(
    shown: crate::conversation::scene_objects::ReleaseShown,
    before: Option<i32>,
    now: i32,
) -> Vec<i32> {
    let current = if shown.pause {
        crate::game::performing::PAUSE_ROW
    } else {
        before.unwrap_or(now)
    };
    let mut rows = Vec::with_capacity(1 + usize::from(shown.replay.is_some()));
    rows.push(current);
    if let Some(replay) = shown.replay {
        rows.push(replay);
    }
    rows
}
