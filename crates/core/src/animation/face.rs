//! A face's clock, hold and fade (issue #392; creature/face.rs is the Bevy side): the engine's FaceFX player as DAOLib
//! dev/ANIMATION.md "The face" reads it (PlayVO 0x00A5DA60, the face player 0x0084EEF0, `StopAnimation` 0x0084EC40, the
//! player's `Update` 0x00850FB0), and the pose it puts on the bones ([`FacePose`], `ApplyPose` 0x0084F550, #470).

use crate::math::{Quat, Vec3};

/// How long a stopped face takes to ease to rest (0x00B2B56C).
pub const FADE: f32 = 2.0;

/// How much of the fade's weight each second since its start takes away: the double 0.5 at 0x00AE70F8 (`FMUL` at 0x0085102C).
pub const FADE_PER_SECOND: f32 = 0.5;

/// How many emotion weights the face's material takes: `mml_fEmotionsMapWeight`, two vectors of four (`ApplyPose` writes
/// entries 0 and 1 of the material's vectors, 0x0084F5F8 and 0x0084F61C).
pub const EMOTIONS: usize = 8;

/// The time a face's curves are evaluated at: its instance's local time ([`Instance::local_time`], which a tick that finds the
/// animation over leaves at or past its end), held at the end once it has run its length (the pose the finishing tick made is
/// what the fade then eases out).
pub fn face_time(local: f32, end: f32) -> f32 {
    local.min(end)
}

/// The snapshot's weight at `now`, the fade having begun at `since` on the frame clock (`Update` 0x00850FB0, 0x00851005 to
/// 0x00851042; both doubles there, +0x70 and +0x68, their difference stored as a float at 0x0085100C): w = 1 - 0.5 d for d,
/// the seconds since, above 0 and under 2.0 ([`FADE`], [`FADE_PER_SECOND`]); 0 at d <= 0 and from 2.0 on (the weight
/// starts at 0 and only that range sets it).
pub fn fade_weight(now: f64, since: f64) -> f32 {
    let d = (now - since) as f32;
    if d > 0.0 && d < FADE {
        1.0 - d * FADE_PER_SECOND
    } else {
        0.0
    }
}

/// What the actor instance's tick reports (`FxActorInstance::Tick`, called by the player's `Update` 0x00850FB0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// 0: not begun yet.
    NotStarted,
    /// Running.
    Running,
    /// 2: it has run its length.
    Finished,
}

/// A playing face animation as `OC3Ent::Face::FxActorInstance` keeps it (`PlayAnim` 0x00A0C0A0 starts it, `Tick` 0x00A0BAF0 runs
/// it each frame the player's `Update` 0x00850FB0 gives it). The instance's clock is its first tick's frame time (+0x20, the
/// -2^31 sentinel until then), less a lead (+0x2C): the animation's start when that is before 0 (a face whose first key is ahead
/// of its voice begins that long before it), so its local time (+0x28) begins at that start and reaches 0 once the lead has gone.
/// Once the sound is heard its position is the local time. The first tick whose local time reaches 0 tells `Update` to start the
/// voice ([`Tick::NotStarted`], once: +0x30 is then set); one whose local time reaches the animation's end finishes it.
/// `PlayAnim`'s no-lead byte (+0x31) is 0 for every caller there is (the player's `PlayAnimation` and `Update`'s restart), so it
/// is not kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    anim_start: f32,
    anim_end: f32,
    /// +0x20: the clock of the first tick less the lead, none before it.
    start: Option<f64>,
    /// +0x2C.
    lead: f32,
    /// +0x28.
    local: f32,
    /// +0x30: the voice has been told to start.
    begun: bool,
    /// State 1 (playing); false is state 2.
    playing: bool,
}

impl Instance {
    /// `PlayAnim` found the animation (0x00A0C312 to 0x00A0C33A): state 1, the clock and the lead not yet taken, not begun. An
    /// animation not found leaves the instance stopped and plays no face, so no `Instance` is made of it.
    pub fn play(anim_start: f32, anim_end: f32) -> Self {
        Self {
            anim_start,
            anim_end,
            start: None,
            lead: 0.0,
            local: 0.0,
            begun: false,
            playing: true,
        }
    }

    /// Part of `FacialAnimation::FacialAnimationPlayer::SeekAnimation`: `SeekAnimation` (0x00850BB0), the instance's half, for the animation `anim` (its start and end, or none where the group or
    /// the animation is not found) and the seek's `to`: the answer is the new instance and the time its curves are put at. The
    /// seek stops the player and plays the animation again (`PlayAnimAt` 0x00A0C370 runs `PlayAnim` 0x00A0C0A0 first), which
    /// leaves the instance in state 1 with its clock unset ([`Instance::play`]): its next tick takes the frame's time as the
    /// start, so the face plays on from the animation's start, not from `to`. The curves are first put at `to` plus the
    /// animation's start (0x00850F76 to 0x00850F85; `to` unchanged where it is not found) and `ApplyPose(0, 0, 0, 0)` puts that
    /// pose on the bones, which the same frame's `Update` (0x00850FB0, after the cut's update) puts over. With no animation
    /// `PlayAnimAt` leaves the instance in state 2 (0x00A0C56E to 0x00A0C5AC).
    pub fn seek_animation_instance(anim: Option<(f32, f32)>, to: f32) -> (Self, f32) {
        match anim {
            Some((start, end)) => (Self::play(start, end), to + start),
            None => (
                Self {
                    playing: false,
                    ..Self::play(0.0, 0.0)
                },
                to,
            ),
        }
    }

    /// Whether the instance is still in state 1.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The local time (+0x28) the last tick evaluated the curves at; negative while the lead runs.
    pub fn local_time(&self) -> f32 {
        self.local
    }

    /// `FxActorInstance::Tick` (0x00A0BAF0) for a playing instance, at frame time `clock` with the sound's position in seconds or -1
    /// (`Update` passes -1 where it has none, 0x00AE2E00): the first tick takes the clock and the lead (0x00A0BC91 to 0x00A0BCB9); the
    /// local time is the position when it is 0 or more (and the clock is rebased to it, 0x00A0BCC8), else the clock since the start
    /// less the lead; one that reaches the end finishes the instance (0x00A0BD73: state 2, the animation let go) and answers
    /// [`Tick::Finished`] (a NaN time does not finish); else the first time it is 0 or more answers [`Tick::NotStarted`] once
    /// (0x00A0BDD2), and every other tick [`Tick::Running`]. A stopped instance is not ticked by `Update`; it answers finished.
    pub fn tick(&mut self, clock: f64, position: f32) -> Tick {
        if !self.playing {
            return Tick::Finished;
        }
        if self.start.is_none() {
            self.start = Some(clock);
            self.lead = if self.anim_start < 0.0 { -self.anim_start } else { 0.0 };
        }
        if position >= 0.0 {
            self.local = position;
            self.start = Some(clock - f64::from(position) - f64::from(self.lead));
        } else {
            let since = clock - self.start.unwrap_or(clock);
            self.local = since as f32 - self.lead;
        }
        if self.local >= self.anim_end {
            self.playing = false;
            return Tick::Finished;
        }
        if !self.begun && self.local >= 0.0 {
            self.begun = true;
            return Tick::NotStarted;
        }
        Tick::Running
    }
}

/// What the player's `Update` (0x00850FB0) does after a tick of a face that was playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The face is what starts the voice: its tick said not begun and a sound is attached (`SoundEventInstance::Start`).
    pub voice_start: bool,
    /// A finished face with the looping flag (+0x7C) stops its voice and plays its animation again.
    pub restart: bool,
}

/// The player's decision after `tick` (it was `playing`: its instance not already finished; the engine's `Update` does
/// nothing of this otherwise). `looping` is `PlayAnimation`'s fifth argument, which `PlayVO` passes as 0.
pub fn step(tick: Tick, playing: bool, looping: bool, has_voice: bool) -> Step {
    Step {
        voice_start: tick == Tick::NotStarted && has_voice && playing,
        restart: tick == Tick::Finished && looping,
    }
}

/// A face animation's length as the player reports it (`FacialAnimationPlayer::GetAnimDuration` 0x0084E8B0): the animation's end,
/// or its end less its start where that is longer (a start before 0, the lead of its first key, adds to the length).
pub fn face_duration(start: f32, end: f32) -> f32 {
    end.max(end - start)
}

/// The clock a face is ticked with: the voice's position when one is heard and the manager's ignore flag
/// (`SetIgnoreVoicePosition` 0x0084D370, the byte at +0xC8 that `UpdatePlayers` 0x0084CAF0 hands each `Update`; only
/// the `capturemovie` launch option sets it) is clear, else none and FaceFX's own clock.
pub fn clock_position(heard: Option<f32>, ignore_voice_position: bool) -> Option<f32> {
    heard.filter(|_| !ignore_voice_position)
}

/// Whether a bone takes the face's pose: its bind level (`BoneArray` +0x54) is at least the player's (+0x80; `ApplyPose`
/// 0x0084F550). `PlayVO` plays at level 0, so every bound bone; a cut's face at its `FaHeadMove` byte.
pub fn bone_takes(bone_level: i32, player_level: i32) -> bool {
    player_level <= bone_level
}

/// The nodes whose subtrees `Object::SetFacialAnimationPlayer` (0x0054BCC0) binds, by level, as the object's vtable slots
/// 60, 59 and 61 name them (`g_neckNodeName`, `g_headBaseNodeName`, `g_mouthBaseNodeName`: constants, L"Neck", L"headBase",
/// L"mouthBase"; read by lib-agent-2, DAOLib 69d990e, ANIMATION.md "The face's level").
pub const BIND_ROOTS: [&str; 3] = ["Neck", "headBase", "mouthBase"];

/// The levels the three bind passes of `Object::SetFacialAnimationPlayer` (0x0054BCC0) give a skeleton's nodes (`BindBone`
/// 0x0084EA30 binds one node, writing its level at +0x54). `Neck` is found from the root down, depth first (a node, then
/// each child's subtree in turn) and without case (`FindRootNodeByName` 0x005426E0, `ObjectNode::FindNodeByName`
/// 0x0055E280's `EqualsNoCase`); none under a root fails the bind (0x0054BD7A): None for the whole. Each pass walks its root's subtree breadth first (a list queue, 0x005671E0), binding
/// each node it takes at its level, and looks among the children it meets for the next pass's root, by the exact name
/// (`std::operator==` 0x004C0DE0): the first met is the next root and is not queued, so neither it nor its subtree takes
/// this level. Pass 0 starts from `Neck`'s children (`Neck` itself is not bound) and looks for `headBase`; pass 1 starts
/// from that `headBase` and looks for `mouthBase`; pass 2 binds that `mouthBase` and its subtree. A pass whose root was not
/// met is skipped, and the passes after it: a `headBase` not under `Neck`, or a `mouthBase` not under `headBase`, binds
/// nothing. A node under none is not bound (None) and no face moves it. `names` and `parents` (a node's parent's index)
/// describe the nodes; a node's children are met in index order, and each node with no parent is a root, in index order.
///
/// Left: the release of the object's last player (0x0054BCE9) and the player's own root node (0x0054BD27), the exe's
/// player objects where Paragon has one `FaceRig` a creature; the bool returned (0x0054BE43), `BindBone`'s results ORed,
/// where Paragon's rig resolves each actor bone's level by its name.
pub fn bind_levels<S: AsRef<str>>(names: &[S], parents: &[Option<usize>]) -> Option<Vec<Option<i32>>> {
    let mut children = vec![Vec::new(); names.len()];
    for (node, parent) in parents.iter().enumerate() {
        if let Some(p) = *parent {
            children[p].push(node);
        }
    }
    // Depth first from each root in turn, a node before its children. Only a tree hangs from a root: a cycle in
    // `parents` has none and is never entered.
    let mut stack: Vec<usize> = (0..names.len()).filter(|&n| parents[n].is_none()).rev().collect();
    let neck = loop {
        let node = stack.pop()?;
        if names[node].as_ref().eq_ignore_ascii_case(BIND_ROOTS[0]) {
            break node;
        }
        stack.extend(children[node].iter().rev());
    };
    let mut levels = vec![None; names.len()];
    let mut queue: std::collections::VecDeque<usize> = children[neck].iter().copied().collect();
    let mut level = 0;
    loop {
        // The next pass's root, looked for by name among the children this pass meets (none after mouthBase's pass).
        let wanted = BIND_ROOTS.get(level as usize + 1).copied();
        let mut next = None;
        while let Some(node) = queue.pop_front() {
            levels[node] = Some(level);
            for &child in &children[node] {
                if next.is_none() && wanted.is_some_and(|w| names[child].as_ref() == w) {
                    next = Some(child);
                } else {
                    queue.push_back(child);
                }
            }
        }
        let Some(root) = next else { break };
        queue = std::collections::VecDeque::from([root]);
        level += 1;
    }
    Some(levels)
}

/// The turn `ApplyPose` (0x0084F550) hands the node of a bone at its reference: the turn from the reference is no turn,
/// and the hand-over {x, z, y, -w} (the product with the reference's conjugate, 0x0085029D to 0x00850397, its w negated at 0x00850397)
/// makes that (0, 0, 0, -1), the same rotation as the identity.
pub const REST_TURN: Quat = Quat::from_xyzw(0.0, 0.0, 0.0, -1.0);

/// A bone's face transform as `ApplyPose` (0x0084F550) hands it to its node (`ObjectNode::SetFaceFXTransform` 0x0055E000,
/// the node's slot 1, called at 0x008505B5 with the turn, the move and the scale; it keeps the turn and the move and drops
/// the scale, so no scale is kept here): the turn from the reference as {x, z, y, -w} and the move from it, (position -
/// reference) / 100 with y and z swapped (0x008503AE to 0x008503CA). The node composes rotation = this turn x animated and translation = animated +
/// this move (`ObjectNode::UpdateWorldTransform` 0x0055E9D0), and keeps what it was last handed until it is handed another
/// or is put at rest ([`FacePose::reset_head_base_node_to_rest`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandedBone {
    pub turn: Quat,
    pub moved: Vec3,
}

impl HandedBone {
    /// A bone at its reference: what `ApplyPose` hands with its rest argument set (the bone's reference taken for its
    /// pose, 0x0084FAE6 and 0x0084FAF4 on), before the snapshot is added.
    pub const REST: Self = Self {
        turn: REST_TURN,
        moved: Vec3::ZERO,
    };

    /// A record's start: `PoseVector::Resize` (0x00850850) makes each entry's two turns (0, 0, 0, 1). Its moves it leaves
    /// unset: the entry's constructor writes the two turns and nothing else (daodecomp
    /// `include/FacialAnimation/FacialAnimationPlayer.h`, `PoseEntry()`), so a move starts as the allocation's bytes, which
    /// no rule can follow; taken as none here. The node's own start is no turn and no move (`ObjectNode::ObjectNode`
    /// 0x0055ED20: the FaceFX turn at node +0xF0 made (0, 0, 0, 1), 0x0055EDB3 to 0x0055EDCD, and the move at +0x130 the
    /// zero vector, 0x0055EE5B to 0x0055EE7F; `SetFaceFXTransform` is reached through the interface at node +8), so a
    /// bone no face has been put on is left as its animation has it.
    pub const UNSET: Self = Self {
        turn: Quat::IDENTITY,
        moved: Vec3::ZERO,
    };

    /// `ApplyPose`'s snapshot term (0x0085041A to 0x00850590, taken when the weight is above 0): the move plus `w` times
    /// the snapshot's (0x00850477 to 0x008504C4), and the turn times `Quaternion::Slerp` (0x004CBC10) from no turn
    /// (`Vector4f::UnitW`, 0x004CC020) to the snapshot's at `w`, multiplied on the right (`Quaternion::Multiply` 0x004CB640
    /// at 0x008504FD with the bone's turn first).
    pub fn with_snapshot(self, snapshot: Self, w: f32) -> Self {
        Self {
            turn: self.turn * Quat::IDENTITY.slerp(snapshot.turn, w),
            moved: self.moved + snapshot.moved * w,
        }
    }
}

/// One actor bone's record in the player (`BoneArray`, 0x58 bytes an entry at the player's +0x14).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseEntry {
    /// +0x54: the level `BindBone` (0x0084EA30) bound the bone's node at; None where no node is bound (the node +0 null:
    /// `ApplyPose` skips the bone, 0x0084FA85).
    pub level: Option<i32>,
    /// +0x04 (the turn) and +0x14 (the move): the pose the fade eases out.
    pub snapshot: HandedBone,
    /// +0x2C (the turn) and +0x3C (the move): what the node was last handed.
    pub last: HandedBone,
    /// The node's own FaceFX turn (`ObjectNode` +0xF0) and move (+0x130), which its world transform is made with
    /// (`UpdateWorldTransform` 0x0055E9D0): what it was last handed (`SetFaceFXTransform` 0x0055E000), or none since
    /// [`FacePose::reset_head_base_node_to_rest`] cleared it. The record's `last` is the player's and is not cleared
    /// with it, so the two differ from a reset until the node is handed again.
    pub node: HandedBone,
}

/// What the player's `Update` (0x00850FB0) puts on the bones this frame, after it has taken the frame's time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    /// A stop asked for the rest pose (+0x7D, `StopAnimation`'s first argument): `ApplyPose(0, w, rest 1, 0)` once
    /// (0x00851044 to 0x0085106E), the face not ticked; the flag is cleared.
    Rest,
    /// The instance is playing: it is ticked and its pose put on with the snapshot at the fade's weight,
    /// `ApplyPose(now, w, rest 0, tick == 2)` (0x00851195).
    Face,
    /// The instance is stopped and the fade's weight is above 0: the rest pose with the snapshot at it,
    /// `ApplyPose(now, w, rest 1, 0)` (0x008510A1 to 0x008510D9).
    Fade,
    /// Nothing is put on: the nodes keep what they were last handed.
    Nothing,
}

/// A face's pose to put on: each actor bone as handed to its node, and the emotion weights of its face graph's
/// `FxEmotionsWeightNode`s (by their "Material parameter index").
#[derive(Clone, Copy, Debug)]
pub struct FaceFrame<'a> {
    pub bones: &'a [HandedBone],
    pub emotions: &'a [f32; EMOTIONS],
}

/// The pose half of `FacialAnimation::FacialAnimationPlayer`: what each bound bone was last handed, the snapshot the fade
/// eases out and when it began, and the levels the bones are put on at. One a face player, so one a creature's figure: a
/// face played over another's fade goes on with it, both on the bones together (`ApplyPose` 0x0084F550 adds the snapshot
/// to the playing face's pose, #470).
///
/// Left: an emotion weight no `FxEmotionsWeightNode` of the actor drives is left as the material had it by `ApplyPose`
/// (the loop at 0x0084F650 writes only the driven components); the face evaluated here (DAOLib's `facefx::Evaluate`) answers 0 for
/// one, not saying which it drives, so the face's eight are taken whole.
#[derive(Clone, Debug, PartialEq)]
pub struct FacePose {
    bones: Vec<PoseEntry>,
    /// +0x28 and +0x38: the emotion weights the fade eases out (zero from the constructor, 0x008509A0).
    emotions_snapshot: [f32; EMOTIONS],
    /// +0x48 and +0x58: the emotion weights last written to the face's material (zero from the constructor).
    emotions_last: [f32; EMOTIONS],
    /// +0x68: when the fade began on the frame clock; None is the -1.0 the constructor and `CancelFadeOut` (0x0084E790)
    /// write, which `Update` reads as no fade (it weighs the fade only for a start of 0 or more, 0x00851005).
    fade_since: Option<f64>,
    /// +0x70: the frame time of the last `Update` (0 from the constructor), which a stop's fade begins from.
    updated: f64,
    /// +0x78: the player's level when `ApplyPose`'s tail last took the snapshot (0x008507A0); the snapshot is put on only
    /// the bones bound at or above it (0x00850456). None before the first: the constructor does not write it (inferred,
    /// #169: its value then is the allocation's, read here as letting every bound bone take the snapshot).
    snapshot_level: Option<i32>,
    /// +0x7D: a stop asked for the rest pose (`StopAnimation`'s first argument); `PlayAnimation` clears it.
    rest_pending: bool,
    /// +0x80: the level of the face last played (`PlayAnimation`'s fourth argument); 2 from the constructor.
    level: i32,
}

/// The player's level before any face is played (the constructor's +0x80, 0x008509A0).
pub const CONSTRUCTED_LEVEL: i32 = 2;

impl FacePose {
    /// `FacialAnimationPlayer::Create` (0x008512E0): the constructor's state and one record an actor bone (`Resize`), each
    /// bound at its level (`Object::SetFacialAnimationPlayer` 0x0054BCC0's `BindBone`s; None for a bone not bound).
    pub fn new(levels: impl IntoIterator<Item = Option<i32>>) -> Self {
        Self {
            bones: levels
                .into_iter()
                .map(|level| PoseEntry {
                    level,
                    snapshot: HandedBone::UNSET,
                    last: HandedBone::UNSET,
                    node: HandedBone::UNSET,
                })
                .collect(),
            emotions_snapshot: [0.0; EMOTIONS],
            emotions_last: [0.0; EMOTIONS],
            fade_since: None,
            updated: 0.0,
            snapshot_level: None,
            rest_pending: false,
            level: CONSTRUCTED_LEVEL,
        }
    }

    /// Each actor bone's record.
    pub fn bones(&self) -> &[PoseEntry] {
        &self.bones
    }

    /// The emotion weights last written to the face's material (+0x48, +0x58), which it keeps while nothing is put on.
    pub fn emotions(&self) -> [f32; EMOTIONS] {
        self.emotions_last
    }

    /// The level the bones are put on at (+0x80).
    pub fn level(&self) -> i32 {
        self.level
    }

    /// When the fade began (+0x68), none while there is none.
    pub fn fade_since(&self) -> Option<f64> {
        self.fade_since
    }

    /// `FacialAnimationPlayer::StopAnimation` (0x0084EC40), `playing` whether the instance is playing (it is there and not
    /// in state 2): `rest` (its first argument) is kept at +0x7D whatever the instance's state; a stopped instance is left
    /// as it is, so a fade already running goes on from its start; a playing one is stopped, the fade begins at the last
    /// update's time (+0x68 = +0x70), and what each bone and the material were last handed becomes the snapshot. Its second
    /// argument stops the voice attached to a playing face (0x0084EE21) and lets it go (+0x10 = 0, 0x0084EE26), which the
    /// app does: a voice is a sound of the audio's side. Whether a playing face was stopped is returned (AL, 0x0084EE2D),
    /// so whether a voice attached to it is let go.
    ///
    /// Left: the record's third vector (+0x48 to +0x20, the scale, 0x0084EDF1 to 0x0084EE06) is not kept, the node dropping
    /// the scale it is handed ([`HandedBone`]); `BoneArray::s_default` (0x00C13888, 0x0084ECE1) stands for a record past the
    /// array's end, which the loop's own bound (0x0084ECB1) never lets through; and the instance's own stop
    /// (`FxActorInstance::StopAnim`, 0x0084EC62) is the app's, which takes the creature's face away.
    pub fn stop_animation(&mut self, playing: bool, rest: bool) -> bool {
        self.rest_pending = rest;
        if !playing {
            return false;
        }
        self.fade_since = Some(self.updated);
        self.emotions_snapshot = self.emotions_last;
        for entry in &mut self.bones {
            entry.snapshot = entry.last;
        }
        true
    }

    /// `FacialAnimationPlayer::CancelFadeOut` (0x0084E790): no fade (+0x68 = -1.0), so `Update` puts nothing on and the
    /// nodes keep what they were last handed.
    pub fn cancel_fade_out(&mut self) {
        self.fade_since = None;
    }

    /// `FacialAnimationPlayer::PlayAnimation` (0x0084EEF0), the pose's half: the player stopped first (`StopAnimation(0, 1)`,
    /// slot 7 at 0x0084EF23, `playing` the instance before), then the face's level kept (+0x80) and the rest flag cleared
    /// (+0x7D). A face played over a fade does not end it: the snapshot goes on easing out under the new face. The stop's
    /// second argument is set, so whether the face before was playing is returned: its voice, if it had one, is stopped.
    pub fn play_animation(&mut self, playing: bool, level: i32) -> bool {
        let stopped = self.stop_animation(playing, false);
        self.level = level;
        self.rest_pending = false;
        stopped
    }

    /// The start of the player's `Update` (0x00850FB0) at frame time `now`, `playing` whether the instance is playing: the
    /// time kept (+0x70), the fade's weight ([`fade_weight`] from +0x68, 0 with none), and which pose is put on.
    pub fn update(&mut self, now: f64, playing: bool) -> (Update, f32) {
        self.updated = now;
        let w = self.fade_since.map_or(0.0, |since| fade_weight(now, since));
        let what = if std::mem::take(&mut self.rest_pending) {
            Update::Rest
        } else if playing {
            Update::Face
        } else if w > 0.0 {
            Update::Fade
        } else {
            Update::Nothing
        };
        (what, w)
    }

    /// `FacialAnimationPlayer::ApplyPose` (0x0084F550) at frame time `at` with the fade's weight `w`: the face's pose, or the
    /// rest pose where `face` is none (its rest argument), with the snapshot times `w` added where `w` is above 0 (a NaN or
    /// 0 or less adds nothing, 0x0084F706 and 0x00850414).
    /// - `shown` is its animatable's answer (slot +0x10 of the object's face interface, the call at 0x0084F56D:
    ///   `Object::MarkDirtyIfShown` 0x00542980, the object's flag word having [`crate::rendering::scene_object::SHOWN`] and not
    ///   [`crate::rendering::scene_object::SUPPRESSED`]). Of an object not shown the material and the bones are left as they are and
    ///   nothing becomes the snapshot (the jump at 0x0084F571 passes both), but the tail below still runs: a face that
    ///   finishes on a hidden figure begins its fade from the snapshot it had.
    /// - The emotion weights (0x0084F5DC to 0x0084F96A): the face's, or 0 at rest; plus `w` times the snapshot's; what
    ///   the material was last given.
    /// - Each actor bone bound at or above the player's level (+0x80, 0x0084FAC6; [`bone_takes`]): the face's turn and move, or the
    ///   rest's, the snapshot added ([`HandedBone::with_snapshot`]) where the bone is bound at or above the snapshot's level
    ///   (+0x78), handed to its node (0x008505B5) and kept as the bone's last (0x008505E4 on).
    /// - `snapshot` (its last argument, which `Update` passes as the tick having finished the face): the emotion weights and
    ///   each bone handed become the snapshot, and the fade begins at `at` with the snapshot's level the player's
    ///   (0x008507A0), so a face that runs its length eases out over [`FADE`] as a stopped one does.
    ///
    /// Left: the two bytes `MarkDirtyIfShown` sets on a shown object (+0xDC and +0xDD of the interface, 0x005429A8), the
    /// renderer's mark that its nodes' transforms are to be made again, which Bevy's transform propagation does every frame.
    pub fn apply_pose(&mut self, shown: bool, at: f64, w: f32, face: Option<FaceFrame<'_>>, snapshot: bool) {
        if shown {
            self.put_on(w, face, snapshot);
        }
        if snapshot {
            self.fade_since = Some(at);
            self.snapshot_level = Some(self.level);
        }
    }

    /// The body of `ApplyPose` (0x0084F577 to 0x00850788) for a shown object: the emotion weights and the bones.
    fn put_on(&mut self, w: f32, face: Option<FaceFrame<'_>>, snapshot: bool) {
        let mut emotions = face.map_or([0.0; EMOTIONS], |f| *f.emotions);
        if w > 0.0 {
            for (e, s) in emotions.iter_mut().zip(self.emotions_snapshot) {
                *e += w * s;
            }
        }
        self.emotions_last = emotions;
        if snapshot {
            self.emotions_snapshot = emotions;
        }
        let (level, snapshot_level) = (self.level, self.snapshot_level);
        for (i, entry) in self.bones.iter_mut().enumerate() {
            let Some(bound) = entry.level else { continue };
            if !bone_takes(bound, level) {
                continue;
            }
            let mut out = face.and_then(|f| f.bones.get(i).copied()).unwrap_or(HandedBone::REST);
            if w > 0.0 && snapshot_level.is_none_or(|l| bone_takes(bound, l)) {
                out = out.with_snapshot(entry.snapshot, w);
            }
            entry.last = out;
            entry.node = out;
            if snapshot {
                entry.snapshot = out;
            }
        }
    }

    /// `GraphicsStructures::Object::ResetHeadBaseNodeToRest` (0x00543410, slot +0x9C of the object's vtable), the face's
    /// half: the node named `headBase` ([`BIND_ROOTS`], the object's slot +0xEC, `GetHeadBaseNodeName` 0x00543DE0) is
    /// looked for from the object's root (`FindRootNodeByName` 0x005426E0) and, where there is one, it and every node
    /// under it are put at rest (`ObjectNode::ResetToRestPose` 0x0055E160, which calls itself on each child): the FaceFX
    /// turn made no turn (+0xF0, `Vector4f(1)` 0x004CC060, the unit w) and the FaceFX move the zero vector (+0x130), so
    /// [`HandedBone::UNSET`]. `under_head_base` says of each actor bone whether its node is one of those
    /// ([`head_base_subtree`]); a bone past its end is not.
    ///
    /// Only the node is written. The player's record of what it handed (`last`), its snapshot and its fade stand, so a
    /// stop after the reset still eases out the pose the bones last had, and the next pose handed puts the node's back.
    ///
    /// Left: the node's animated turn set to its resource's (+0xE0 from the +0x174 resource's +4) and its animated move
    /// zeroed (+0x120), the pose the animation task writes: Bevy's clips write the animated bones every frame and the app
    /// peels the face off the rest (creature/face.rs `restore`), so a bone of the face nothing animates is at its rest
    /// already.
    pub fn reset_head_base_node_to_rest(&mut self, under_head_base: &[bool]) {
        for (entry, _) in self.bones.iter_mut().zip(under_head_base).filter(|(_, under)| **under) {
            entry.node = HandedBone::UNSET;
        }
    }
}

/// The nodes `Object::ResetHeadBaseNodeToRest` (0x00543410) puts at rest: the first node named `headBase`
/// ([`BIND_ROOTS`]) from the root down, depth first (a node, then each child's subtree in turn) and without case
/// (`FindRootNodeByName` 0x005426E0, `ObjectNode::FindNodeByName` 0x0055E280's `EqualsNoCase`), and every node under it
/// (`ObjectNode::ResetToRestPose` 0x0055E160 runs on each child in turn). With no such node none is (the `JZ` at
/// 0x00543428). `names` and `parents` (a node's parent's index) describe the nodes as [`bind_levels`] takes them: a
/// node's children are met in index order, and each node with no parent is a root, in index order.
pub fn head_base_subtree<S: AsRef<str>>(names: &[S], parents: &[Option<usize>]) -> Vec<bool> {
    let mut children = vec![Vec::new(); names.len()];
    for (node, parent) in parents.iter().enumerate() {
        if let Some(p) = *parent {
            children[p].push(node);
        }
    }
    let mut under = vec![false; names.len()];
    // Depth first from each root in turn, a node before its children; a cycle in `parents` hangs from no root.
    let mut stack: Vec<usize> = (0..names.len()).filter(|&n| parents[n].is_none()).rev().collect();
    let head_base = loop {
        let Some(node) = stack.pop() else { return under };
        if names[node].as_ref().eq_ignore_ascii_case(BIND_ROOTS[1]) {
            break node;
        }
        stack.extend(children[node].iter().rev());
    };
    let mut stack = vec![head_base];
    while let Some(node) = stack.pop() {
        under[node] = true;
        stack.extend(&children[node]);
    }
    under
}

/// The face's name of a voice clip: its sample's, `36667_m` of `bhm100_jowan/36667_m.wav`.
pub fn line_of(clip_name: &str) -> &str {
    let tail = clip_name.rsplit('/').next().unwrap_or(clip_name);
    tail.split(['.', ' ']).next().unwrap_or(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_names_its_face() {
        assert_eq!(line_of("bhm100_jowan/36667_m.wav"), "36667_m");
        assert_eq!(line_of("36658_m (tone)"), "36658_m");
        assert_eq!(line_of("179932_f.wav"), "179932_f");
    }

    /// A face is held at its animation's end and a fade weighs 0 until it has begun, 1 - 0.5 d after, 0 from 2 s on (0x00851005 to
    /// 0x0085102A).
    #[test]
    fn a_face_holds_its_last_pose_then_eases_to_rest() {
        assert_eq!(face_time(1.5, 4.0), 1.5);
        assert_eq!(face_time(-0.25, 4.0), -0.25, "the lead's time is before the animation");
        assert_eq!(face_time(7.0, 4.0), 4.0);
        assert_eq!(fade_weight(10.0, 10.0), 0.0, "d = 0: the weight is 0 (0x0085101B)");
        assert_eq!(fade_weight(9.0, 10.0), 0.0, "a fade not begun");
        assert_eq!(fade_weight(11.0, 10.0), 0.5);
        assert_eq!(fade_weight(12.0, 10.0), 0.0, "d = 2.0 and over: 0 (0x0085102A)");
        assert_eq!(fade_weight(13.0, 10.0), 0.0);
    }

    /// 0x00A0BAF0: the first tick takes the clock and the lead, so the local time begins at the animation's negative start and the
    /// tick that first reaches 0 says not begun, once (0x00A0BDD2); the animation's end finishes it (0x00A0BD73).
    #[test]
    fn a_tick_starts_before_zero_by_the_lead_and_says_not_begun_once() {
        let mut face = Instance::play(-0.25, 2.0);
        assert!(face.is_playing());
        assert_eq!(face.tick(10.0, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.25, "the lead is |start| (0x00A0BC97)");
        assert_eq!(face.tick(10.125, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.125);
        assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.0);
        assert_eq!(face.tick(10.5, -1.0), Tick::Running, "told once");
        assert_eq!(face.tick(12.25, -1.0), Tick::Finished, "local time 2.0 is the end");
        assert!(!face.is_playing());
        assert_eq!(face.tick(12.5, -1.0), Tick::Finished);
    }

    /// With no negative start the first tick is at local time 0 and says not begun at once; the lead is 0 (0x00A0BC91).
    #[test]
    fn an_animation_starting_at_zero_begins_on_the_first_tick() {
        let mut face = Instance::play(0.0, 2.0);
        assert_eq!(face.tick(5.0, -1.0), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.0);
        let mut later = Instance::play(0.4, 2.0);
        assert_eq!(later.tick(5.0, -1.0), Tick::NotStarted);
    }

    /// The sound's position, when it is 0 or more, is the local time and the clock is rebased to it (0x00A0BCC8); a later tick
    /// without one (-1) goes on from that rebased clock.
    #[test]
    fn the_sounds_position_is_the_local_time_and_rebases_the_clock() {
        let mut face = Instance::play(-0.25, 10.0);
        assert_eq!(face.tick(1.0, -1.0), Tick::Running);
        assert_eq!(face.tick(1.5, 0.75), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.75);
        assert_eq!(face.tick(2.0, -1.0), Tick::Running);
        assert!((face.local_time() - 1.25).abs() < 1e-6, "{}", face.local_time());
        // A voice position of 0 counts (0x00A0BCC8: >= 0).
        let mut zero = Instance::play(0.0, 1.0);
        assert_eq!(zero.tick(3.0, 0.0), Tick::NotStarted);
        assert_eq!(zero.local_time(), 0.0);
    }

    /// A seek plays the animation again: the clock is the next tick's, so the face goes on from the animation's start, and the
    /// pose is put at `to` plus that start.
    #[test]
    fn a_seek_plays_the_animation_again_from_its_start() {
        let (mut face, at) = Instance::seek_animation_instance(Some((-0.25, 4.0)), 1.5);
        assert!((at - 1.25).abs() < 1e-6);
        assert_eq!(face.tick(3.0, -1.0), Tick::Running);
        assert!((face.local_time() + 0.25).abs() < 1e-6, "the lead again, not `to`");
        assert_eq!(
            face.tick(3.25, -1.0),
            Tick::NotStarted,
            "the voice is told again at local time 0"
        );
        let (stopped, at) = Instance::seek_animation_instance(None, 1.5);
        assert!(!stopped.is_playing() && at == 1.5);
    }

    /// The face drives its voice's start, and a finished looping face restarts while a non-looping one holds (0x00850FB0).
    #[test]
    fn the_face_starts_the_voice_and_a_looping_face_restarts() {
        assert!(step(Tick::NotStarted, true, false, true).voice_start);
        assert!(!step(Tick::NotStarted, true, false, false).voice_start);
        assert!(!step(Tick::Running, true, false, true).voice_start);
        assert!(
            !step(Tick::NotStarted, false, false, true).voice_start,
            "a state read as 2 before the tick (0x00851184)"
        );
        assert!(step(Tick::Finished, true, true, true).restart);
        assert!(!step(Tick::Finished, true, false, true).restart);
        assert_eq!(clock_position(Some(1.0), false), Some(1.0));
        assert_eq!(clock_position(Some(1.0), true), None);
    }

    /// The three passes (0x0054BCC0): Neck's descendants at 0, the headBase met under it and below at 1, the mouthBase met
    /// under that and below at 2; a bone outside Neck is not bound; a face at level 1 moves only headBase's subtree's
    /// (BindBone 0x0084EA30, ApplyPose 0x0084F550).
    #[test]
    fn the_three_bind_passes_give_the_levels() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 root, 1 spine, 2 Neck, 3 head, 4 headBase, 5 jaw, 6 mouthBase, 7 lip, 8 arm, 9 twist.
        let names = [
            "root", "spine", neck, "head", head_base, "jaw", mouth_base, "lip", "arm", "twist",
        ];
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(4),
            Some(6),
            Some(1),
            Some(2),
        ];
        let levels = bind_levels(&names, &parents).expect("neck");
        assert_eq!(
            levels,
            [
                None,
                None,
                None,
                Some(0),
                Some(1),
                Some(1),
                Some(2),
                Some(2),
                None,
                Some(0)
            ]
        );
        let takes = |level| -> Vec<bool> { levels.iter().map(|l| l.is_some_and(|l| bone_takes(l, level))).collect() };
        assert_eq!(
            takes(0),
            [false, false, false, true, true, true, true, true, false, true]
        );
        assert_eq!(
            takes(1),
            [false, false, false, false, true, true, true, true, false, false]
        );
        assert_eq!(
            takes(2),
            [false, false, false, false, false, false, true, true, false, false]
        );
    }

    /// No node named Neck fails the bind (0x0054BD7A), even with a headBase and mouthBase.
    #[test]
    fn no_neck_fails_the_bind() {
        assert_eq!(bind_levels(&["a", "b"], &[None, Some(0)]), None);
        let [_, head_base, mouth_base] = BIND_ROOTS;
        assert_eq!(
            bind_levels(&["a", head_base, mouth_base], &[None, Some(0), Some(1)]),
            None
        );
    }

    /// Neck is found without case (0x0055E280's EqualsNoCase) and is not bound itself; its descendants are, at 0.
    #[test]
    fn neck_is_found_without_case_and_not_bound() {
        let levels = bind_levels(&["root", "nEcK", "x", "y"], &[None, Some(0), Some(1), Some(2)]).expect("neck");
        assert_eq!(levels, [None, None, Some(0), Some(0)]);
    }

    /// Pass 0 queues Neck's children unlooked-at (0x0054BDB0): a headBase that is Neck's own child is not found, and it
    /// and everything under it take level 0.
    #[test]
    fn a_head_base_right_under_neck_is_not_found() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        let levels = bind_levels(&[neck, head_base, mouth_base], &[None, Some(0), Some(1)]).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(0)]);
    }

    /// headBase is compared exactly (`std::operator==` 0x004C0DE0): one in another case is not found, so nothing takes 1 or 2.
    #[test]
    fn a_head_base_in_another_case_is_not_found() {
        let [neck, _, mouth_base] = BIND_ROOTS;
        let levels =
            bind_levels(&[neck, "a", "headbase", mouth_base], &[None, Some(0), Some(1), Some(2)]).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(0), Some(0)]);
    }

    /// headBase is looked for under Neck alone: one elsewhere binds nothing, nor does a mouthBase under it (0x0054BF25).
    #[test]
    fn a_head_base_outside_neck_binds_nothing() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        let names = ["root", neck, "a", head_base, "b", mouth_base];
        let levels = bind_levels(&names, &[None, Some(0), Some(1), Some(0), Some(3), Some(3)]).expect("neck");
        assert_eq!(levels, [None, None, Some(0), None, None, None]);
    }

    /// mouthBase is looked for under the headBase found alone, by its exact name: one under Neck but not under headBase,
    /// or one in another case, is not found and takes the level of the pass that met it (0x0054C05D).
    #[test]
    fn a_mouth_base_outside_head_base_is_not_found() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 Neck, 1 a, 2 headBase, 3 x, 4 mouthBase beside headBase.
        let levels = bind_levels(
            &[neck, "a", head_base, "x", mouth_base],
            &[None, Some(0), Some(1), Some(2), Some(1)],
        )
        .expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(0)]);
        // 0 Neck, 1 a, 2 headBase, 3 mouthbase under it, 4 lip.
        let levels = bind_levels(
            &[neck, "a", head_base, "mouthbase", "lip"],
            &[None, Some(0), Some(1), Some(2), Some(3)],
        )
        .expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(1)]);
    }

    /// Of two children of the next root's name, the first met is the root (0x0054BEC0, 0x0054BFFA): the second is queued
    /// as any node and, with its subtree, takes the pass's level.
    #[test]
    fn the_first_root_met_is_taken() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 Neck, 1 a, 2 headBase, 3 headBase, 4 y under 3, 5 mouthBase under 2.
        let names = [neck, "a", head_base, head_base, "y", mouth_base];
        let levels = bind_levels(&names, &[None, Some(0), Some(1), Some(1), Some(3), Some(2)]).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(0), Some(0), Some(2)]);
    }

    /// Neck is found from the root down, depth first and without case (FindNodeByName 0x0055E280: the node, then each
    /// child's subtree in turn): of two, the one in the first child's subtree, not the root's later child.
    #[test]
    fn neck_is_the_first_depth_first() {
        // 0 root, 1 a, 2 NECK under root, 3 neck under a, 4 x under 2, 5 y under 3.
        let names = ["root", "a", "NECK", "neck", "x", "y"];
        let levels = bind_levels(&names, &[None, Some(0), Some(0), Some(1), Some(2), Some(3)]).expect("neck");
        assert_eq!(levels, [None, None, None, None, None, Some(0)]);
    }

    /// The mouthBase met under headBase by its exact name (0x0054C01C) and all under it bind at 2; with none there, pass
    /// 2 does not run and headBase's subtree stays at 1 (0x0054C05D).
    #[test]
    fn the_mouth_base_pass_runs_only_for_one_met_under_head_base() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 Neck, 1 a, 2 headBase, 3 jaw, 4 mouthBase under jaw, 5 lip, 6 tip.
        let parents = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)];
        let levels = bind_levels(&[neck, "a", head_base, "jaw", mouth_base, "lip", "tip"], &parents).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(2), Some(2), Some(2)]);
        let levels = bind_levels(&[neck, "a", head_base, "jaw", "b", "lip", "tip"], &parents).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(1), Some(1), Some(1)]);
    }

    fn moved(x: f32, y: f32, z: f32) -> HandedBone {
        HandedBone {
            turn: REST_TURN,
            moved: Vec3::new(x, y, z),
        }
    }

    fn frame<'a>(bones: &'a [HandedBone], emotions: &'a [f32; EMOTIONS]) -> Option<FaceFrame<'a>> {
        Some(FaceFrame { bones, emotions })
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6
    }

    /// A face that runs its length takes the snapshot and begins the fade on that frame (`ApplyPose`'s tail, 0x008507A0,
    /// with `Update`'s tick == 2), the face put on whole that frame; the frames after put the rest with the snapshot at
    /// 1 - 0.5 d (`Update`'s fade-only branch, 0x008510A1).
    #[test]
    fn a_finished_face_eases_to_rest_too() {
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        let face = [moved(1.0, 0.0, 0.0)];
        assert_eq!(pose.update(5.0, true), (Update::Face, 0.0));
        pose.apply_pose(true, 5.0, 0.0, frame(&face, &[0.0; EMOTIONS]), true);
        assert_eq!(pose.bones()[0].last, face[0], "the finishing frame: the face at full");
        assert_eq!(pose.fade_since(), Some(5.0));
        assert_eq!(pose.update(6.0, false), (Update::Fade, 0.5));
        pose.apply_pose(true, 6.0, 0.5, None, false);
        assert!(near(pose.bones()[0].last.moved, Vec3::new(0.5, 0.0, 0.0)));
        assert_eq!(
            pose.update(7.0, false),
            (Update::Nothing, 0.0),
            "2 s on: nothing is put on"
        );
        assert!(
            near(pose.bones()[0].last.moved, Vec3::new(0.5, 0.0, 0.0)),
            "the node keeps what it was last handed"
        );
    }

    /// #470: a face played over a fading one is put on with the old one's snapshot at the fade's weight (`ApplyPose`,
    /// 0x0085041A to 0x00850590): the move added times w, the turn times Slerp(no turn, the snapshot's, w); the new face's
    /// `PlayAnimation` (0x0084EEF0) stops the old one first, which snapshots it and begins the fade, and does not end it.
    #[test]
    fn a_face_played_over_a_fade_is_put_on_with_its_snapshot() {
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let old = [HandedBone {
            turn: quarter,
            moved: Vec3::new(1.0, 0.0, 0.0),
        }];
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&old, &[0.0; EMOTIONS]), false);
        // The next line's face: StopAnimation(0, 1) on the playing face, then the new one.
        pose.play_animation(true, 0);
        assert_eq!(
            pose.fade_since(),
            Some(1.0),
            "the fade begins at the last update (+0x68 = +0x70)"
        );
        let new = [HandedBone {
            turn: Quat::IDENTITY,
            moved: Vec3::new(0.0, 2.0, 0.0),
        }];
        let (what, w) = pose.update(1.5, true);
        assert_eq!((what, w), (Update::Face, 0.75));
        pose.apply_pose(true, 1.5, w, frame(&new, &[0.0; EMOTIONS]), false);
        let last = pose.bones()[0].last;
        assert!(near(last.moved, Vec3::new(0.75, 2.0, 0.0)), "{:?}", last.moved);
        assert_eq!(last.turn, Quat::IDENTITY * Quat::IDENTITY.slerp(quarter, 0.75));
        assert!((last.turn.z.atan2(last.turn.w) * 2.0 - 0.75 * std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        assert_eq!(pose.fade_since(), Some(1.0), "the new face does not end the fade");
    }

    /// `StopAnimation` (0x0084EC40) snapshots what the bones were last handed, the snapshot under the face included, and of
    /// a face no longer playing (one that ran its length) it changes nothing: its fade goes on from its start.
    #[test]
    fn a_stop_snapshots_what_was_handed_and_a_finished_face_keeps_its_fade() {
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        let (old, new) = ([moved(1.0, 0.0, 0.0)], [moved(0.0, 2.0, 0.0)]);
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&old, &[0.0; EMOTIONS]), false);
        pose.play_animation(true, 0);
        pose.update(1.5, true);
        pose.apply_pose(true, 1.5, 0.75, frame(&new, &[0.0; EMOTIONS]), false);
        pose.stop_animation(true, false);
        assert_eq!(pose.fade_since(), Some(1.5));
        assert!(
            near(pose.bones()[0].snapshot.moved, Vec3::new(0.75, 2.0, 0.0)),
            "the composed pose, not the new face's alone"
        );
        let mut finished = FacePose::new([Some(0)]);
        finished.play_animation(false, 0);
        finished.update(3.0, true);
        finished.apply_pose(true, 3.0, 0.0, frame(&old, &[0.0; EMOTIONS]), true);
        let before = finished.clone();
        finished.stop_animation(false, false);
        assert_eq!(
            finished, before,
            "a stopped instance is left as it is (StopAnimation's early return)"
        );
    }

    /// A pose whose face has been put on once at `now`: bone 0 turned a quarter and moved, bone 1 moved, the emotions set.
    fn handed_at(now: f64) -> (FacePose, [HandedBone; 2], [f32; EMOTIONS]) {
        let mut pose = FacePose::new([Some(0), Some(0)]);
        pose.play_animation(false, 0);
        let face = [
            HandedBone {
                turn: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                moved: Vec3::new(1.0, 2.0, 3.0),
            },
            moved(0.0, 0.0, 4.0),
        ];
        let mut emotions = [0.0; EMOTIONS];
        emotions[1] = 0.6;
        emotions[6] = 0.2;
        pose.update(now, true);
        pose.apply_pose(true, now, 0.0, frame(&face, &emotions), false);
        (pose, face, emotions)
    }

    /// `StopAnimation` 0x0084EC40 keeps its first argument (+0x7D at 0x0084EC4C) before it asks whether the instance plays,
    /// so a stop for rest of a face not playing still puts the rest on at the next update.
    #[test]
    fn stop_animation_0x0084ec40_keeps_the_rest_flag_of_a_face_not_playing() {
        let (mut pose, ..) = handed_at(1.0);
        assert!(!pose.stop_animation(false, true));
        assert_eq!(pose.update(1.5, false), (Update::Rest, 0.0));
        let (mut playing, ..) = handed_at(1.0);
        assert!(playing.stop_animation(true, true));
        assert_eq!(playing.update(1.5, false).0, Update::Rest);
    }

    /// `StopAnimation` 0x0084EC40 of an instance not playing (none, or state 2) returns at 0x0084EE33: no fade begun, no
    /// snapshot taken, and false returned, so no voice is stopped.
    #[test]
    fn stop_animation_0x0084ec40_of_a_face_not_playing_changes_nothing() {
        let (mut pose, ..) = handed_at(1.0);
        pose.update(2.0, false);
        let before = pose.clone();
        assert!(!pose.stop_animation(false, false));
        assert_eq!(pose, before);
        assert_eq!(pose.fade_since(), None);
        assert!(pose.bones().iter().all(|b| b.snapshot == HandedBone::UNSET));
    }

    /// `StopAnimation` 0x0084EC40 of a playing face begins the fade at the last update's time (+0x68 = +0x70, 0x0084EC67).
    #[test]
    fn stop_animation_0x0084ec40_begins_the_fade_at_the_last_update() {
        let (mut pose, ..) = handed_at(1.25);
        assert!(pose.stop_animation(true, false));
        assert_eq!(pose.fade_since(), Some(1.25));
        assert_eq!(pose.update(2.25, false), (Update::Fade, 1.0 - FADE_PER_SECOND));
    }

    /// `StopAnimation` 0x0084EC40 snapshots the emotion weights last written to the material (+0x48 from +0x28, +0x58 from
    /// +0x38): the fade then puts them on at its weight.
    #[test]
    fn stop_animation_0x0084ec40_snapshots_the_emotions_last_written() {
        let (mut pose, _, emotions) = handed_at(1.0);
        pose.stop_animation(true, false);
        let (what, w) = pose.update(2.0, false);
        assert_eq!((what, w), (Update::Fade, 0.5));
        pose.apply_pose(true, 2.0, w, None, false);
        for (got, was) in pose.emotions().iter().zip(emotions) {
            assert!((got - was * 0.5).abs() < 1e-6, "{got} against {was}");
        }
    }

    /// `StopAnimation` 0x0084EC40 copies every bone's last-handed turn and move into its snapshot (the loop 0x0084EC90 to
    /// 0x0084EE09 over each 0x58-byte record).
    #[test]
    fn stop_animation_0x0084ec40_snapshots_every_bone_last_handed() {
        let (mut pose, face, _) = handed_at(1.0);
        pose.stop_animation(true, false);
        let snapshots: Vec<HandedBone> = pose.bones().iter().map(|b| b.snapshot).collect();
        assert_eq!(snapshots, face);
        assert_eq!(pose.bones()[0].last, face[0], "what was handed is kept");
    }

    /// `StopAnimation` 0x0084EC40's second argument stops the voice of a playing face (0x0084EE21); `PlayAnimation` passes 1,
    /// so a face played over a playing one says its voice is stopped, and over one not playing it does not.
    #[test]
    fn stop_animation_0x0084ec40_from_play_animation_stops_a_playing_faces_voice() {
        let (mut pose, ..) = handed_at(1.0);
        assert!(pose.play_animation(true, 1), "the playing face's voice is stopped");
        assert_eq!(pose.level(), 1);
        let (mut quiet, ..) = handed_at(1.0);
        assert!(!quiet.play_animation(false, 0), "a stopped face has no voice to stop");
    }

    /// `StopAnimation` 0x0084EC40 lets the voice go (+0x10 = 0 at 0x0084EE26) and the face is stopped, so a second stop
    /// stops no voice and keeps the fade the first began.
    #[test]
    fn stop_animation_0x0084ec40_twice_stops_the_voice_once() {
        let (mut pose, ..) = handed_at(1.0);
        assert!(pose.stop_animation(true, false));
        pose.update(1.5, false);
        assert!(!pose.stop_animation(false, false));
        assert_eq!(pose.fade_since(), Some(1.0));
    }

    /// `StopAnimation` 0x0084EC40 answers true for a playing face it stopped (AL = 1 at 0x0084EE2D), whichever its first
    /// argument, and false for one not playing (AL = 0 at 0x0084EE33).
    #[test]
    fn stop_animation_0x0084ec40_answers_whether_a_playing_face_was_stopped() {
        for rest in [false, true] {
            let (mut pose, ..) = handed_at(1.0);
            assert!(pose.stop_animation(true, rest));
            let (mut pose, ..) = handed_at(1.0);
            assert!(!pose.stop_animation(false, rest));
        }
    }

    /// `PlayAnimation` 0x0084EEF0 stops the player first (`StopAnimation(0, 1)`, slot 0x1C at 0x0084EF23): a playing face
    /// is snapshotted and its fade begins at the last update; a fade already running goes on under the new face.
    #[test]
    fn play_animation_0x0084eef0_stops_the_face_before_and_keeps_its_fade() {
        let (mut pose, face, _) = handed_at(2.0);
        pose.play_animation(true, 0);
        assert_eq!(pose.fade_since(), Some(2.0));
        assert_eq!(pose.bones()[0].snapshot, face[0]);
        pose.update(2.5, true);
        pose.play_animation(false, 0);
        assert_eq!(pose.fade_since(), Some(2.0), "a face over a fade does not end it");
        assert_eq!(pose.update(3.0, true), (Update::Face, 0.5));
    }

    /// `PlayAnimation` 0x0084EEF0's stop has its second argument set: the voice of a face still playing is stopped (true),
    /// a face not playing has none to stop.
    #[test]
    fn play_animation_0x0084eef0_stops_the_voice_of_a_playing_face_only() {
        let (mut pose, ..) = handed_at(1.0);
        assert!(pose.play_animation(true, 0));
        assert!(!pose.play_animation(false, 0));
    }

    /// `PlayAnimation` 0x0084EEF0 clears the rest flag (+0x7D, 0x0084EF58): a stop for rest before it puts no rest on.
    #[test]
    fn play_animation_0x0084eef0_clears_a_stop_for_rest() {
        let (mut pose, ..) = handed_at(1.0);
        pose.stop_animation(true, true);
        pose.play_animation(false, 0);
        assert_eq!(pose.update(1.5, true).0, Update::Face);
    }

    /// `PlayAnimation` 0x0084EEF0 keeps the face's level (+0x80, 0x0084EF5B): a bone bound below it is not put on.
    #[test]
    fn play_animation_0x0084eef0_keeps_the_level_the_face_is_put_on_at() {
        let mut pose = FacePose::new([Some(0), Some(1)]);
        assert_eq!(pose.level(), CONSTRUCTED_LEVEL);
        pose.play_animation(false, 1);
        assert_eq!(pose.level(), 1);
        let face = [moved(1.0, 0.0, 0.0), moved(2.0, 0.0, 0.0)];
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &[0.0; EMOTIONS]), false);
        assert_eq!(
            pose.bones()[0].last,
            HandedBone::UNSET,
            "bound at 0, under the face's 1"
        );
        assert_eq!(pose.bones()[1].last, face[1]);
    }

    /// `PlayAnimation` 0x0084EEF0 whose `PlayAnim` fails (no such animation in the set, 0x0084F02D) has stopped the face
    /// and kept the level already: nothing plays, and the stopped face's snapshot eases out.
    #[test]
    fn play_animation_0x0084eef0_without_the_animation_still_stops_the_face() {
        let (mut pose, face, _) = handed_at(1.0);
        assert!(pose.play_animation(true, 1));
        assert_eq!(pose.level(), 1);
        let (what, w) = pose.update(2.0, false);
        assert_eq!((what, w), (Update::Fade, 0.5));
        pose.apply_pose(true, 2.0, w, None, false);
        assert_eq!(
            pose.bones()[0].last,
            face[0],
            "bound at 0, under the level kept: it keeps what it was handed"
        );
        assert_eq!(pose.bones()[0].snapshot, face[0]);
        assert_eq!(pose.fade_since(), Some(1.0));
    }

    /// The level gates (0x0084FAC6, 0x00850456): a bone bound below the player's level is not put on and keeps what it was
    /// handed; the snapshot goes on only the bones at or above the level it was taken at; an unbound bone is never put on.
    #[test]
    fn the_levels_gate_the_face_and_the_snapshot() {
        let mut pose = FacePose::new([Some(0), Some(1), None]);
        assert_eq!(pose.level(), CONSTRUCTED_LEVEL);
        pose.play_animation(false, 1);
        let face = [moved(1.0, 0.0, 0.0), moved(2.0, 0.0, 0.0), moved(3.0, 0.0, 0.0)];
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &[0.0; EMOTIONS]), true);
        assert_eq!(pose.bones()[0].last, HandedBone::UNSET, "level 0 under a face at 1");
        assert_eq!(pose.bones()[1].last, face[1]);
        assert_eq!(pose.bones()[2].last, HandedBone::UNSET, "no node bound");
        // A line's face at level 0 over that fade: bone 0 takes the face alone (below the snapshot's level 1), bone 1 both.
        pose.play_animation(false, 0);
        let next = [moved(0.0, 1.0, 0.0), moved(0.0, 1.0, 0.0), moved(0.0, 1.0, 0.0)];
        let (_, w) = pose.update(2.0, true);
        assert_eq!(w, 0.5);
        pose.apply_pose(true, 2.0, w, frame(&next, &[0.0; EMOTIONS]), false);
        assert_eq!(pose.bones()[0].last, next[0]);
        assert!(near(pose.bones()[1].last.moved, Vec3::new(1.0, 1.0, 0.0)));
        assert_eq!(pose.bones()[2].last, HandedBone::UNSET);
    }

    /// `CancelFadeOut` (0x0084E790) ends the fade: `Update` puts nothing on and the nodes keep their last pose. A stop asking
    /// for the rest (+0x7D) puts the rest on once, the face not ticked, then the update goes on as before (0x00851044).
    #[test]
    fn a_cancelled_fade_puts_nothing_on_and_a_stop_for_rest_puts_the_rest_once() {
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        let face = [moved(1.0, 0.0, 0.0)];
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &[0.0; EMOTIONS]), false);
        pose.stop_animation(true, false);
        pose.cancel_fade_out();
        assert_eq!(pose.update(1.5, false), (Update::Nothing, 0.0));
        assert_eq!(pose.bones()[0].last, face[0]);
        pose.stop_animation(false, true);
        assert_eq!(pose.update(1.6, false), (Update::Rest, 0.0));
        pose.apply_pose(true, 0.0, 0.0, None, false);
        assert_eq!(pose.bones()[0].last, HandedBone::REST);
        assert_eq!(pose.update(1.7, false), (Update::Nothing, 0.0), "once");
        pose.stop_animation(false, true);
        pose.play_animation(false, 0);
        assert_eq!(
            pose.update(1.8, true).0,
            Update::Face,
            "PlayAnimation clears the rest flag"
        );
    }

    /// The emotion weights fade with the snapshot (0x0084F70C to 0x0084F96A): the face's plus w times the snapshot's, and
    /// the material keeps the last weights while nothing is put on.
    #[test]
    fn the_emotion_weights_fade_with_the_snapshot() {
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        let mut smile = [0.0; EMOTIONS];
        smile[3] = 0.8;
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&[], &smile), false);
        assert_eq!(pose.emotions(), smile);
        pose.stop_animation(true, false);
        let (what, w) = pose.update(2.0, false);
        assert_eq!((what, w), (Update::Fade, 0.5));
        pose.apply_pose(true, 2.0, w, None, false);
        assert!((pose.emotions()[3] - 0.4).abs() < 1e-6);
        let mut frown = [0.0; EMOTIONS];
        frown[5] = 1.0;
        pose.play_animation(false, 0);
        let (_, w) = pose.update(2.5, true);
        pose.apply_pose(true, 2.5, w, frame(&[], &frown), false);
        assert!((pose.emotions()[3] - 0.8 * 0.25).abs() < 1e-6 && pose.emotions()[5] == 1.0);
    }

    /// A face's duration is its end, plus the lead of a first key before 0.
    #[test]
    fn a_faces_duration_counts_a_lead_before_zero() {
        assert_eq!(face_duration(-0.27, 4.0), 4.27);
        assert_eq!(face_duration(0.0, 4.0), 4.0);
        assert_eq!(face_duration(0.5, 4.0), 4.0, "a start after 0 does not shorten it");
    }

    // The face player's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.

    /// FxActorInstance::Tick 0x00A0BAF0: the local time begins at the animation's negative start (the lead) and the tick that first
    /// reaches 0 says not begun, once (0x00A0BDD2): the face starts the voice at its lead.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_starts_the_voice_at_its_lead() {
        let mut face = Instance::play(-0.25, 2.0);
        assert_eq!(face.tick(10.0, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.25);
        assert_eq!(face.tick(10.125, -1.0), Tick::Running);
        assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
        assert_eq!(face.tick(10.5, -1.0), Tick::Running);
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the animation's end is reached when the local time, lead included, does (0x00A0BD73).
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_finishes_at_the_end_plus_the_lead() {
        let mut face = Instance::play(-0.25, 2.0);
        face.tick(10.0, -1.0);
        assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
        assert_eq!(
            face.tick(12.0, -1.0),
            Tick::Running,
            "the clock since the start is 2.0, the local time 1.75"
        );
        assert_eq!(face.tick(12.25, -1.0), Tick::Finished);
        assert!(!face.is_playing());
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the sound's position, once it is 0 or more, is the local time (0x00A0BCC8).
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_follows_the_sounds_position() {
        let mut face = Instance::play(-0.25, 10.0);
        face.tick(1.0, -1.0);
        assert_eq!(face.tick(1.5, 0.75), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.75);
        assert_eq!(face.tick(2.0, -1.0), Tick::Running);
        assert!((face.local_time() - 1.25).abs() < 1e-6);
    }

    /// FxActorInstance::Tick 0x00A0BAF0: with no negative start there is no lead (0x00A0BC91) and the first tick begins the voice.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_has_no_lead_for_a_start_after_zero() {
        assert_eq!(Instance::play(0.0, 2.0).tick(5.0, -1.0), Tick::NotStarted);
        assert_eq!(Instance::play(0.4, 2.0).tick(5.0, -1.0), Tick::NotStarted);
    }

    /// FacialAnimationPlayer::Update 0x00850FB0: the face starts the voice it has attached on tick 0 (0x00851184), and a finished
    /// looping face stops it and plays again (0x008511D2).
    #[test]
    fn facial_animation_player_update_0x00850fb0_starts_and_restarts_the_voice() {
        assert!(step(Tick::NotStarted, true, false, true).voice_start);
        assert!(!step(Tick::NotStarted, true, false, false).voice_start);
        assert!(!step(Tick::NotStarted, false, false, true).voice_start);
        assert!(!step(Tick::Running, true, false, true).voice_start);
        assert!(step(Tick::Finished, true, true, true).restart);
        assert!(!step(Tick::Finished, true, false, true).restart);
    }

    /// FacialAnimationPlayer::Update 0x00850FB0: the fade weighs 1 - 0.5 d between 0 and 2 s after it began, 0 at d <= 0 and from 2 s on
    /// (0x00851005 to 0x0085102A); with no fade begun (-1.0) the weight is 0, and a stopped face with none puts nothing on.
    #[test]
    fn facial_animation_player_update_0x00850fb0_fades_over_two_seconds() {
        assert_eq!(fade_weight(10.0, 10.0), 0.0);
        assert_eq!(fade_weight(11.0, 10.0), 0.5);
        assert_eq!(fade_weight(12.0, 10.0), 0.0);
        let mut pose = FacePose::new([Some(0)]);
        assert_eq!(pose.update(5.0, false), (Update::Nothing, 0.0));
        assert_eq!(pose.update(5.0, true), (Update::Face, 0.0));
        pose.stop_animation(true, false);
        assert_eq!(
            pose.update(6.0, false),
            (Update::Fade, 0.5),
            "from the last update's 5.0"
        );
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 keeps its frame time (+0x70, 0x00850FF2): a stop after it begins the fade there.
    #[test]
    fn facial_animation_player_update_0x00850fb0_keeps_the_frame_time() {
        let mut pose = FacePose::new([Some(0)]);
        pose.update(3.0, true);
        pose.update(3.25, true);
        pose.stop_animation(true, false);
        assert_eq!(pose.fade_since(), Some(3.25));
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 weighs the fade 1 - 0.5 d only for a start of 0 or more and d in (0, 2.0)
    /// (0x00851005 to 0x00851036): a start at 0 counts, and no fade (-1.0, `CancelFadeOut`) weighs 0.
    #[test]
    fn facial_animation_player_update_0x00850fb0_weighs_the_fade_from_a_start_of_zero_or_more() {
        assert_eq!(fade_weight(1.0, 0.0), 1.0 - FADE_PER_SECOND);
        assert_eq!(fade_weight(1.5, 0.0), 0.25);
        assert_eq!(fade_weight(-1.0, 0.0), 0.0, "before its start");
        assert_eq!(fade_weight(f64::from(FADE) - 0.5, 0.0), 0.25);
        assert_eq!(fade_weight(f64::from(FADE), 0.0), 0.0, "from 2 s on");
        let (mut pose, ..) = handed_at(1.0);
        pose.stop_animation(true, false);
        pose.cancel_fade_out();
        assert_eq!(pose.update(1.5, false), (Update::Nothing, 0.0));
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 with the rest flag (+0x7D): the rest pose at the fade's weight, the face not
    /// ticked, the flag cleared (0x0085103E to 0x0085106E), so the next update ticks the face again.
    #[test]
    fn facial_animation_player_update_0x00850fb0_puts_the_rest_on_once() {
        let (mut pose, ..) = handed_at(1.0);
        pose.stop_animation(true, true);
        assert_eq!(
            pose.update(2.0, true),
            (Update::Rest, 0.5),
            "a playing face is not ticked"
        );
        pose.apply_pose(true, 0.0, 0.5, None, false);
        assert_eq!(pose.update(2.5, true), (Update::Face, 0.25));
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 puts a playing face on at the fade's weight (0x00851197 to 0x008511B3): the
    /// snapshot of the face before goes on under it.
    #[test]
    fn facial_animation_player_update_0x00850fb0_puts_a_playing_face_on_with_the_fade() {
        let (mut pose, face, _) = handed_at(1.0);
        pose.play_animation(true, 0);
        let (what, w) = pose.update(2.0, true);
        assert_eq!((what, w), (Update::Face, 0.5));
        let next = [moved(0.0, 0.0, 0.0), moved(0.0, 0.0, 0.0)];
        pose.apply_pose(true, 2.0, w, frame(&next, &[0.0; EMOTIONS]), false);
        assert!(near(pose.bones()[1].last.moved, face[1].moved * 0.5));
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 hands ApplyPose `tick == 2` (0x0085119B): the tick that finishes the face
    /// snapshots what it puts on and begins the fade there, so it eases out over 2 s.
    #[test]
    fn facial_animation_player_update_0x00850fb0_a_finishing_tick_begins_the_fade() {
        let mut instance = Instance::play(0.0, 1.0);
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        assert_eq!(instance.tick(10.0, -1.0), Tick::NotStarted);
        let tick = instance.tick(11.0, -1.0);
        assert_eq!(tick, Tick::Finished);
        let face = [moved(2.0, 0.0, 0.0)];
        let (_, w) = pose.update(11.0, true);
        pose.apply_pose(true, 11.0, w, frame(&face, &[0.0; EMOTIONS]), tick == Tick::Finished);
        assert_eq!(pose.fade_since(), Some(11.0));
        assert_eq!(pose.bones()[0].snapshot, face[0]);
        assert_eq!(pose.update(12.0, instance.is_playing()), (Update::Fade, 0.5));
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 ticks at the sound's position where it has one and the ignore flag is clear,
    /// else -1 (0x008510DE to 0x00851146); the first tick at local time 0 or more starts the attached voice (0x00851188).
    #[test]
    fn facial_animation_player_update_0x00850fb0_ticks_at_the_voice_and_starts_it() {
        assert_eq!(clock_position(Some(1.5), false), Some(1.5));
        assert_eq!(clock_position(Some(1.5), true), None);
        assert_eq!(clock_position(None, false), None);
        let mut heard = Instance::play(0.0, 4.0);
        let tick = heard.tick(10.0, 1.5);
        assert_eq!((tick, heard.local_time()), (Tick::NotStarted, 1.5));
        assert!(step(tick, true, false, true).voice_start);
        let mut led = Instance::play(-0.5, 4.0);
        assert_eq!(led.tick(10.0, -1.0), Tick::Running, "the lead runs first");
        let tick = led.tick(10.5, -1.0);
        assert_eq!(tick, Tick::NotStarted);
        assert!(step(tick, true, false, true).voice_start);
        assert!(!step(led.tick(10.6, -1.0), true, false, true).voice_start, "once");
    }

    /// FacialAnimationPlayer::Update 0x00850FB0: a looping face that finishes stops its voice and plays again (`PlayAnim`,
    /// 0x00851272), not `PlayAnimation`: the player is not stopped, so the fade the finish began goes on under it.
    #[test]
    fn facial_animation_player_update_0x00850fb0_a_looping_face_plays_again_under_its_fade() {
        let mut instance = Instance::play(0.0, 1.0);
        let mut pose = FacePose::new([Some(0)]);
        pose.play_animation(false, 0);
        instance.tick(10.0, -1.0);
        let tick = instance.tick(11.0, -1.0);
        assert!(step(tick, true, true, true).restart);
        assert!(!step(tick, true, false, true).restart);
        let (_, w) = pose.update(11.0, true);
        pose.apply_pose(true, 11.0, w, frame(&[moved(1.0, 0.0, 0.0)], &[0.0; EMOTIONS]), true);
        let again = Instance::play(0.0, 1.0);
        assert!(again.is_playing());
        assert_eq!(pose.update(11.5, again.is_playing()), (Update::Face, 0.75));
        assert_eq!(pose.fade_since(), Some(11.0));
    }

    /// FacialAnimationPlayer::Update 0x00850FB0 with the instance stopped: the rest with the snapshot while the weight is above
    /// 0 (0x008510B1 to 0x008510D4), then nothing, the nodes keeping what they were last handed.
    #[test]
    fn facial_animation_player_update_0x00850fb0_a_stopped_face_fades_then_puts_nothing_on() {
        let (mut pose, face, _) = handed_at(1.0);
        pose.stop_animation(true, false);
        let (what, w) = pose.update(2.5, false);
        assert_eq!((what, w), (Update::Fade, 0.25));
        pose.apply_pose(true, 2.5, w, None, false);
        assert!(near(pose.bones()[1].last.moved, face[1].moved * 0.25));
        let kept = pose.bones()[1].last;
        assert_eq!(pose.update(3.0, false), (Update::Nothing, 0.0));
        assert_eq!(pose.bones()[1].last, kept);
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the curves are evaluated at the local time, before 0 during the lead, held at the end.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_evaluates_curves_at_the_local_time() {
        assert_eq!(face_time(-0.25, 4.0), -0.25);
        assert_eq!(face_time(7.0, 4.0), 4.0);
    }

    /// FacialAnimationPlayer::SeekAnimation 0x00850BB0 (PlayAnimAt 0x00A0C370 over PlayAnim 0x00A0C0A0): the pose is put at `to` plus
    /// the animation's start, and the instance is left playing with its clock unset, so it goes on from the animation's start, not
    /// from `to`, and tells its voice's start again at local time 0.
    #[test]
    fn facial_animation_player_seek_animation_0x00850bb0_plays_on_from_the_animations_start() {
        let (mut face, at) = Instance::seek_animation_instance(Some((-0.25, 4.0)), 1.5);
        assert!((at - 1.25).abs() < 1e-6);
        assert!(face.is_playing());
        assert_eq!(face.tick(7.0, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.25);
        assert_eq!(face.tick(7.25, -1.0), Tick::NotStarted);
    }

    /// PlayAnimAt 0x00A0C370 with no animation (0x00A0C56E to 0x00A0C5AC): the instance is stopped and the pose time is `to`.
    #[test]
    fn facial_animation_player_seek_animation_0x00850bb0_without_the_animation_stops() {
        let (face, at) = Instance::seek_animation_instance(None, 1.5);
        assert!(!face.is_playing());
        assert_eq!(at, 1.5);
    }

    /// Two bones bound at levels 0 and 1, each with a snapshot (moved 1 along x, moved 1 along y) and the emotion
    /// snapshot `emotions`, the snapshot's level 1 and the player's 0.
    fn leveled() -> (FacePose, [HandedBone; 2], [f32; EMOTIONS]) {
        let mut pose = FacePose::new([Some(0), Some(1)]);
        pose.play_animation(false, 0);
        let face = [moved(1.0, 0.0, 0.0), moved(0.0, 1.0, 0.0)];
        let mut emotions = [0.0; EMOTIONS];
        emotions[2] = 0.8;
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &emotions), true);
        pose.play_animation(false, 1);
        pose.apply_pose(false, 1.0, 0.0, None, true);
        pose.play_animation(false, 0);
        (pose, face, emotions)
    }

    /// `ApplyPose` 0x0084F550 asks its animatable first (0x0084F56D, `Object::MarkDirtyIfShown` 0x00542980) and jumps past
    /// the material and the bones for an object not shown (0x0084F571): nothing of the pose changes.
    #[test]
    fn apply_pose_0x0084f550_of_an_object_not_shown_leaves_the_material_and_the_bones() {
        let (mut pose, ..) = handed_at(1.0);
        pose.stop_animation(true, false);
        let before = pose.clone();
        let other = [moved(9.0, 9.0, 9.0), moved(8.0, 8.0, 8.0)];
        pose.apply_pose(false, 2.0, 0.5, frame(&other, &[0.5; EMOTIONS]), false);
        assert_eq!(pose, before, "a face");
        pose.apply_pose(false, 2.0, 0.5, None, false);
        assert_eq!(pose, before, "the rest");
    }

    /// The tail (0x0085078D to 0x008507A3) is after the gate's jump: a face that finishes on an object not shown begins
    /// its fade at the time given and takes the player's level for the snapshot's, with the snapshot it had.
    #[test]
    fn apply_pose_0x0084f550_finishing_not_shown_still_begins_the_fade() {
        let (mut pose, face, emotions) = handed_at(1.0);
        pose.apply_pose(
            false,
            3.0,
            0.0,
            frame(&[moved(9.0, 9.0, 9.0); 2], &[0.5; EMOTIONS]),
            true,
        );
        assert_eq!(pose.fade_since(), Some(3.0));
        assert_eq!(pose.emotions(), emotions);
        for (bone, was) in pose.bones().iter().zip(face) {
            assert_eq!(bone.last, was);
            assert_eq!(bone.snapshot, HandedBone::UNSET, "nothing handed becomes the snapshot");
        }
        // The snapshot's level is the player's (1 in `leveled`): the bone bound at 0 takes no snapshot after.
        let (mut pose, ..) = leveled();
        pose.apply_pose(true, 2.0, 0.5, None, false);
        assert_eq!(pose.bones()[0].last, HandedBone::REST);
        assert!(near(pose.bones()[1].last.moved, Vec3::new(0.0, 0.5, 0.0)));
    }

    /// With its last argument clear the tail writes nothing (0x00850791): the fade's start and the snapshot's level stay.
    #[test]
    fn apply_pose_0x0084f550_without_the_snapshot_argument_keeps_the_fade_start_and_level() {
        let (mut pose, ..) = handed_at(1.0);
        pose.apply_pose(true, 5.0, 0.0, None, false);
        pose.apply_pose(false, 6.0, 0.0, None, false);
        assert_eq!(pose.fade_since(), None);
        pose.stop_animation(true, false);
        pose.apply_pose(true, 7.0, 0.5, None, false);
        pose.apply_pose(false, 8.0, 0.5, None, false);
        assert_eq!(pose.fade_since(), Some(1.0));
        // The snapshot's level stays 1 though the player's is 0: the bone bound at 0 still takes no snapshot.
        let (mut pose, ..) = leveled();
        pose.apply_pose(true, 2.0, 0.5, None, false);
        pose.apply_pose(true, 2.5, 0.5, None, false);
        assert_eq!(pose.bones()[0].last, HandedBone::REST);
    }

    /// The emotion weights (0x0084F5DC to 0x0084F9B9): the face's, or zeros at rest, plus w times the snapshot's where w is
    /// above 0 (0x0084F706: 0, less or NaN adds nothing).
    #[test]
    fn apply_pose_0x0084f550_gives_the_material_the_faces_emotions_and_the_snapshots_at_w() {
        let (mut pose, _, emotions) = handed_at(1.0);
        pose.stop_animation(true, false);
        let mut frown = [0.0; EMOTIONS];
        frown[1] = 0.25;
        frown[4] = 0.5;
        pose.apply_pose(true, 2.0, 0.5, frame(&[], &frown), false);
        for ((got, face), was) in pose.emotions().iter().zip(frown).zip(emotions) {
            assert!(
                (got - (face + 0.5 * was)).abs() < 1e-6,
                "{got} against {face} and {was}"
            );
        }
        for w in [0.0, -1.0, f32::NAN] {
            pose.apply_pose(true, 2.0, w, frame(&[], &frown), false);
            assert_eq!(pose.emotions(), frown, "w {w}");
        }
        pose.apply_pose(true, 2.0, 0.0, None, false);
        assert_eq!(pose.emotions(), [0.0; EMOTIONS], "the rest");
        pose.apply_pose(true, 2.0, 0.5, None, false);
        for (got, was) in pose.emotions().iter().zip(emotions) {
            assert!((got - 0.5 * was).abs() < 1e-6, "{got} against {was}");
        }
    }

    /// With the last argument set the weights just given become the emotion snapshot (0x0084F9BE to 0x0084FA0F); with it
    /// clear the snapshot is kept.
    #[test]
    fn apply_pose_0x0084f550_snapshots_the_emotions_it_gave_when_asked() {
        let mut pose = FacePose::new([None]);
        pose.play_animation(false, 0);
        let (mut smile, mut frown) = ([0.0; EMOTIONS], [0.0; EMOTIONS]);
        smile[0] = 0.5;
        frown[7] = 1.0;
        pose.apply_pose(true, 1.0, 0.0, frame(&[], &smile), true);
        pose.apply_pose(true, 1.5, 0.0, frame(&[], &frown), false);
        pose.apply_pose(true, 2.0, 0.5, None, false);
        let mut half = [0.0; EMOTIONS];
        half[0] = 0.25;
        assert_eq!(pose.emotions(), half);
    }

    /// A bone with no node bound (0x0084FA85) or bound below the player's level (0x0084FACC) is passed: its last and its
    /// snapshot stay; one bound at the level or above is handed.
    #[test]
    fn apply_pose_0x0084f550_hands_only_the_bones_bound_at_or_above_the_level() {
        let mut pose = FacePose::new([None, Some(0), Some(1), Some(2)]);
        pose.play_animation(false, 1);
        let face = [moved(1.0, 0.0, 0.0); 4];
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &[0.0; EMOTIONS]), true);
        let bones = pose.bones();
        for i in [0, 1] {
            assert_eq!(bones[i].last, HandedBone::UNSET, "{i}");
            assert_eq!(bones[i].snapshot, HandedBone::UNSET, "{i}");
        }
        for i in [2, 3] {
            assert_eq!(bones[i].last, face[i], "{i}");
        }
    }

    /// A bone handed takes the face's turn and move, or with the rest argument its reference's (0x0084FAF4 on), which
    /// the hand-over makes [`REST_TURN`] and no move.
    #[test]
    fn apply_pose_0x0084f550_hands_the_faces_pose_or_the_rest() {
        let (mut pose, face, _) = handed_at(1.0);
        assert_eq!(pose.bones()[0].last, face[0]);
        assert_eq!(pose.bones()[1].last, face[1]);
        pose.apply_pose(true, 2.0, 0.0, None, false);
        for bone in pose.bones() {
            assert_eq!(bone.last, HandedBone::REST);
            assert_eq!(bone.last.turn, REST_TURN);
            assert_eq!(bone.last.moved, Vec3::ZERO);
        }
    }

    /// The snapshot term (0x0085040A to 0x0085058E): where w is above 0 and the bone is bound at or above the snapshot's
    /// level (+0x78, 0x00850456), the move takes w times the snapshot's and the turn is multiplied by the slerp from no
    /// turn to the snapshot's at w; a bone bound below that level, or a w of 0, less or NaN, takes none.
    #[test]
    fn apply_pose_0x0084f550_adds_the_snapshot_at_w_to_bones_at_the_snapshots_level() {
        let (mut pose, face, _) = handed_at(1.0);
        pose.stop_animation(true, false);
        let new = [
            HandedBone {
                turn: Quat::IDENTITY,
                moved: Vec3::new(0.0, 0.0, 1.0),
            },
            moved(1.0, 0.0, 0.0),
        ];
        pose.apply_pose(true, 2.0, 0.5, frame(&new, &[0.0; EMOTIONS]), false);
        let last = pose.bones()[0].last;
        assert!(near(last.moved, Vec3::new(0.5, 1.0, 2.5)), "{:?}", last.moved);
        assert_eq!(last.turn, Quat::IDENTITY * Quat::IDENTITY.slerp(face[0].turn, 0.5));
        assert!((last.turn.z.atan2(last.turn.w) * 2.0 - 0.5 * std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        assert!(near(pose.bones()[1].last.moved, Vec3::new(1.0, 0.0, 2.0)));
        for w in [0.0, -1.0, f32::NAN] {
            pose.apply_pose(true, 2.0, w, frame(&new, &[0.0; EMOTIONS]), false);
            assert_eq!(pose.bones()[0].last, new[0], "w {w}");
            assert_eq!(pose.bones()[1].last, new[1], "w {w}");
        }
        // The snapshot's level 1, the player's 0: the bone bound at 0 is handed the face alone, the one at 1 with the snapshot.
        let (mut pose, ..) = leveled();
        let up = [moved(0.0, 0.0, 2.0); 2];
        pose.apply_pose(true, 2.0, 0.5, frame(&up, &[0.0; EMOTIONS]), false);
        assert_eq!(pose.bones()[0].last, up[0]);
        assert!(near(pose.bones()[1].last.moved, Vec3::new(0.0, 0.5, 2.0)));
    }

    /// What a bone is handed is kept as its last (0x008505E4 to 0x00850697), the snapshot's part included, until it is
    /// handed another: a call for an object not shown hands none.
    #[test]
    fn apply_pose_0x0084f550_keeps_what_each_bone_was_handed() {
        let (mut pose, ..) = handed_at(1.0);
        pose.stop_animation(true, false);
        pose.apply_pose(
            true,
            2.0,
            0.5,
            frame(&[moved(0.0, 0.0, 1.0); 2], &[0.0; EMOTIONS]),
            false,
        );
        let handed: Vec<HandedBone> = pose.bones().iter().map(|b| b.last).collect();
        assert!(near(handed[1].moved, Vec3::new(0.0, 0.0, 3.0)));
        pose.apply_pose(false, 3.0, 0.25, None, false);
        let after: Vec<HandedBone> = pose.bones().iter().map(|b| b.last).collect();
        assert_eq!(after, handed);
    }

    /// With the last argument set each bone handed in the call has that pose made its snapshot (0x0085069A to 0x0085077C);
    /// a bone not handed keeps its snapshot, and with the argument clear every snapshot stays.
    #[test]
    fn apply_pose_0x0084f550_snapshots_the_bones_it_handed_when_asked() {
        let mut pose = FacePose::new([Some(0), Some(1)]);
        pose.play_animation(false, 0);
        let first = [moved(1.0, 0.0, 0.0), moved(0.0, 1.0, 0.0)];
        pose.apply_pose(true, 1.0, 0.0, frame(&first, &[0.0; EMOTIONS]), true);
        assert_eq!(pose.bones()[0].snapshot, first[0]);
        assert_eq!(pose.bones()[1].snapshot, first[1]);
        pose.play_animation(false, 1);
        let second = [moved(0.0, 0.0, 5.0); 2];
        pose.apply_pose(true, 2.0, 0.0, frame(&second, &[0.0; EMOTIONS]), true);
        assert_eq!(pose.bones()[0].snapshot, first[0], "bound below the level: not handed");
        assert_eq!(pose.bones()[1].snapshot, second[1]);
        pose.apply_pose(true, 3.0, 0.0, frame(&first, &[0.0; EMOTIONS]), false);
        assert_eq!(pose.bones()[1].snapshot, second[1], "the argument clear");
        assert_eq!(pose.bones()[1].last, first[1]);
    }

    /// Fixture: a skeleton with a face: a root, the neck, the head under it, then a brow and `headBase` under the head, and
    /// a jaw, `mouthBase` and a lip in a line under `headBase`.
    fn head() -> ([&'static str; 8], [Option<usize>; 8]) {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        (
            ["root", neck, "head", "brow", head_base, "jaw", mouth_base, "lip"],
            [None, Some(0), Some(1), Some(2), Some(2), Some(4), Some(5), Some(6)],
        )
    }

    /// Fixture: the bones of [`head`] the face binds: the head and all under it.
    const BOUND: std::ops::Range<usize> = 2..8;
    /// Fixture: the bones of [`head`] at or under `headBase`.
    const UNDER_HEAD_BASE: std::ops::Range<usize> = 4..8;
    /// Fixture: the brow of [`head`], under the head beside `headBase`.
    const BROW: usize = 3;

    /// A pose of [`head`]'s nodes as bones, each handed its own move by a face at level 0.
    fn handed_head() -> (FacePose, Vec<HandedBone>, Vec<bool>) {
        let (names, parents) = head();
        let levels = bind_levels(&names, &parents).expect("a neck");
        let mut pose = FacePose::new(levels);
        pose.play_animation(false, 0);
        let face: Vec<HandedBone> = (1..=names.len()).map(|i| moved(i as f32, 0.0, 0.0)).collect();
        pose.update(1.0, true);
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &[0.0; EMOTIONS]), false);
        (pose, face, head_base_subtree(&names, &parents))
    }

    /// `Actor::Reset`'s tail (0x007D8AFA, `ResetModelAnimation` 0x007CE600 to `Object::ResetHeadBaseNodeToRest` 0x00543410):
    /// `headBase` and every node under it have the FaceFX turn made the unit w (0x0055E1C7 to 0x0055E1FC) and the move
    /// zero (0x0055E1CD), `ResetToRestPose` 0x0055E160 calling itself on each child.
    #[test]
    fn reset_head_base_node_to_rest_0x00543410_clears_the_face_of_head_base_and_all_under_it() {
        let (mut pose, face, under) = handed_head();
        for i in UNDER_HEAD_BASE {
            assert_eq!(pose.bones()[i].node, face[i], "handed before the reset");
        }
        pose.reset_head_base_node_to_rest(&under);
        for i in UNDER_HEAD_BASE {
            assert_eq!(
                pose.bones()[i].node.turn,
                Quat::from_xyzw(0.0, 0.0, 0.0, 1.0),
                "node {i}"
            );
            assert_eq!(pose.bones()[i].node.moved, Vec3::ZERO, "node {i}");
        }
    }

    /// `ResetToRestPose` (0x0055E160) starts at the node found (0x0054342A) and goes down only: a face bone under the neck
    /// but not under `headBase` keeps the turn and move it was handed.
    #[test]
    fn reset_head_base_node_to_rest_0x00543410_leaves_the_nodes_outside_head_base() {
        let (mut pose, face, under) = handed_head();
        pose.reset_head_base_node_to_rest(&under);
        assert_eq!(pose.bones()[BROW].node, face[BROW]);
        assert_eq!(under, [false, false, false, false, true, true, true, true]);
    }

    /// `FindRootNodeByName` (0x005426E0) through `ObjectNode::FindNodeByName` (0x0055E280): a node, then each child's
    /// subtree in turn, the name compared without case (`EqualsNoCase` at 0x0055E29F). The first met is the one reset; a
    /// second of the name in a later subtree is not.
    #[test]
    fn head_base_subtree_0x00543410_is_under_the_first_head_base_met_depth_first_without_case() {
        // root -> a -> HEADBASE -> x ; root -> headBase -> y. The first child's subtree is searched whole before the second.
        let names = ["root", "a", "HEADBASE", "x", BIND_ROOTS[1], "y"];
        let parents = [None, Some(0), Some(1), Some(2), Some(0), Some(4)];
        assert_eq!(
            head_base_subtree(&names, &parents),
            [false, false, true, true, false, false]
        );
    }

    /// 0x00543428: with no node of the name `ResetToRestPose` is not called, so nothing is reset.
    #[test]
    fn reset_head_base_node_to_rest_0x00543410_resets_nothing_without_a_head_base() {
        let names = ["root", BIND_ROOTS[0], "jaw", BIND_ROOTS[2]];
        let parents = [None, Some(0), Some(1), Some(2)];
        let under = head_base_subtree(&names, &parents);
        assert_eq!(under, [false; 4]);
        let mut pose = FacePose::new(bind_levels(&names, &parents).expect("a neck"));
        pose.play_animation(false, 0);
        let face = [moved(1.0, 0.0, 0.0); 4];
        pose.apply_pose(true, 1.0, 0.0, frame(&face, &[0.0; EMOTIONS]), false);
        let before = pose.clone();
        pose.reset_head_base_node_to_rest(&under);
        assert_eq!(pose, before);
    }

    /// 0x0055E160 writes the node only (+0xE0, +0xF0, +0x120, +0x130): the player's record of what it handed stands, so the
    /// stop that follows in the teardown (`StopAnimation` 0x0084EC40 from the actions' destructors, after `Actor::Reset`
    /// 0x007D8920 in `Teardown` 0x007E10A0) snapshots the pose the bones last had and begins its fade as without a reset.
    #[test]
    fn reset_head_base_node_to_rest_0x00543410_leaves_the_players_record_snapshot_and_fade() {
        let (mut pose, face, under) = handed_head();
        let mut plain = pose.clone();
        pose.reset_head_base_node_to_rest(&under);
        for i in BOUND {
            assert_eq!(pose.bones()[i].last, face[i], "bone {i}: the record of what was handed");
        }
        assert_eq!(pose.fade_since(), None);
        assert!(pose.stop_animation(true, false));
        assert!(plain.stop_animation(true, false));
        for i in BOUND {
            assert_eq!(pose.bones()[i].snapshot, face[i], "bone {i}");
            assert_eq!(pose.bones()[i].snapshot, plain.bones()[i].snapshot);
        }
        assert_eq!(pose.fade_since(), plain.fade_since());
    }

    /// The reset keeps nothing: the next pose handed (`SetFaceFXTransform` 0x0055E000 from `ApplyPose` 0x0084F550, here the
    /// fade the teardown's stop began) writes the node's turn and move anew, on the reset bones as on the others.
    #[test]
    fn reset_head_base_node_to_rest_0x00543410_is_undone_by_the_next_pose_handed() {
        let (mut pose, face, under) = handed_head();
        pose.reset_head_base_node_to_rest(&under);
        pose.stop_animation(true, false);
        let (what, w) = pose.update(2.0, false);
        assert_eq!((what, w), (Update::Fade, 0.5));
        pose.apply_pose(true, 2.0, w, None, false);
        for i in BOUND {
            assert!(near(pose.bones()[i].node.moved, face[i].moved * 0.5), "bone {i}");
            assert_eq!(pose.bones()[i].node, pose.bones()[i].last);
        }
    }
}
