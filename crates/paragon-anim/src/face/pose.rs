//! The pose half of `FacialAnimation::FacialAnimationPlayer` (`ApplyPose` 0x0084F550, `StopAnimation` 0x0084EC40,
//! `PlayAnimation` 0x0084EEF0, `Update` 0x00850FB0).

use paragon_math::math::{Quat, Vec3};

use super::bind::bone_takes;
#[cfg(doc)]
use super::bind::{BIND_ROOTS, head_base_subtree};
#[cfg(doc)]
use super::clock::FADE;
use super::clock::fade_weight;

/// How many emotion weights the face's material takes: `mml_fEmotionsMapWeight`, two vectors of four (`ApplyPose`
/// writes entries 0 and 1 of the material's vectors, 0x0084F5F8 and 0x0084F61C).
pub const EMOTIONS: usize = 8;

/// The turn `ApplyPose` (0x0084F550) hands the node of a bone at its reference: the turn from the reference is no turn,
/// and the hand-over {x, z, y, -w} (the product with the reference's conjugate, 0x0085029D to 0x00850397, its w negated
/// at 0x00850397) makes that (0, 0, 0, -1), the same rotation as the identity.
pub const REST_TURN: Quat = Quat::from_xyzw(0.0, 0.0, 0.0, -1.0);

/// The player's level before any face is played (the constructor's +0x80, 0x008509A0).
pub const CONSTRUCTED_LEVEL: i32 = 2;

/// A bone's face transform as `ApplyPose` (0x0084F550) hands it to its node (`ObjectNode::SetFaceFXTransform`
/// 0x0055E000, the node's slot 1, called at 0x008505B5 with the turn, the move and the scale; it keeps the turn and the
/// move and drops the scale, so no scale is kept here): the turn from the reference as {x, z, y, -w} and the move from
/// it, (position - reference) / 100 with y and z swapped (0x008503AE to 0x008503CA). The node composes rotation = this
/// turn x animated and translation = animated + this move (`ObjectNode::UpdateWorldTransform` 0x0055E9D0), and keeps
/// what it was last handed until it is handed another or is put at rest ([`FacePose::reset_head_base_node_to_rest`]).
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

    /// A record's start: `PoseVector::Resize` (0x00850850) makes each entry's two turns (0, 0, 0, 1). Its moves it
    /// leaves unset: the entry's constructor writes the two turns and nothing else (daodecomp
    /// `include/FacialAnimation/FacialAnimationPlayer.h`, `PoseEntry()`), so a move starts as the allocation's bytes,
    /// which no rule can follow; taken as none here. The node's own start is no turn and no move
    /// (`ObjectNode::ObjectNode` 0x0055ED20: the FaceFX turn at node +0xF0 made (0, 0, 0, 1), 0x0055EDB3 to 0x0055EDCD,
    /// and the move at +0x130 the zero vector, 0x0055EE5B to 0x0055EE7F; `SetFaceFXTransform` is reached through the
    /// interface at node +8), so a bone no face has been put on is left as its animation has it.
    pub const UNSET: Self = Self {
        turn: Quat::IDENTITY,
        moved: Vec3::ZERO,
    };

    /// `ApplyPose`'s snapshot term (0x0085041A to 0x00850590, taken when the weight is above 0): the move plus `w`
    /// times the snapshot's (0x00850477 to 0x008504C4), and the turn times `Quaternion::Slerp` (0x004CBC10) from no
    /// turn (`Vector4f::UnitW`, 0x004CC020) to the snapshot's at `w`, multiplied on the right (`Quaternion::Multiply`
    /// 0x004CB640 at 0x008504FD with the bone's turn first).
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
    /// +0x54: the level `BindBone` (0x0084EA30) bound the bone's node at; None where no node is bound (the node +0
    /// null: `ApplyPose` skips the bone, 0x0084FA85).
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

/// The pose half of `FacialAnimation::FacialAnimationPlayer`: what each bound bone was last handed, the snapshot the
/// fade eases out and when it began, and the levels the bones are put on at. One a face player, so one a creature's
/// figure: a face played over another's fade goes on with it, both on the bones together (`ApplyPose` 0x0084F550 adds
/// the snapshot to the playing face's pose, #470).
///
/// Left: an emotion weight no `FxEmotionsWeightNode` of the actor drives is left as the material had it by `ApplyPose`
/// (the loop at 0x0084F650 writes only the driven components); the face evaluated here (DAOLib's `facefx::Evaluate`)
/// answers 0 for one, not saying which it drives, so the face's eight are taken whole.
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
    /// +0x78: the player's level when `ApplyPose`'s tail last took the snapshot (0x008507A0); the snapshot is put on
    /// only the bones bound at or above it (0x00850456). None before the first: the constructor does not write it
    /// (inferred, #169: its value then is the allocation's, read here as letting every bound bone take the snapshot).
    snapshot_level: Option<i32>,
    /// +0x7D: a stop asked for the rest pose (`StopAnimation`'s first argument); `PlayAnimation` clears it.
    rest_pending: bool,
    /// +0x80: the level of the face last played (`PlayAnimation`'s fourth argument); 2 from the constructor.
    level: i32,
}

impl FacePose {
    /// `FacialAnimationPlayer::Create` (0x008512E0): the constructor's state and one record an actor bone (`Resize`),
    /// each bound at its level (`Object::SetFacialAnimationPlayer` 0x0054BCC0's `BindBone`s; None for a bone not
    /// bound).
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

    /// `FacialAnimationPlayer::StopAnimation` (0x0084EC40), `playing` whether the instance is playing (it is there and
    /// not in state 2): `rest` (its first argument) is kept at +0x7D whatever the instance's state; a stopped instance
    /// is left as it is, so a fade already running goes on from its start; a playing one is stopped, the fade begins at
    /// the last update's time (+0x68 = +0x70), and what each bone and the material were last handed becomes the
    /// snapshot. Its second argument stops the voice attached to a playing face (0x0084EE21) and lets it go (+0x10 = 0,
    /// 0x0084EE26), which the app does: a voice is a sound of the audio's side. Whether a playing face was stopped is
    /// returned (AL, 0x0084EE2D), so whether a voice attached to it is let go.
    ///
    /// Left: the record's third vector (+0x48 to +0x20, the scale, 0x0084EDF1 to 0x0084EE06) is not kept, the node
    /// dropping the scale it is handed ([`HandedBone`]); `BoneArray::s_default` (0x00C13888, 0x0084ECE1) stands for a
    /// record past the array's end, which the loop's own bound (0x0084ECB1) never lets through; and the instance's own
    /// stop (`FxActorInstance::StopAnim`, 0x0084EC62) is the app's, which takes the creature's face away.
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

    /// `FacialAnimationPlayer::PlayAnimation` (0x0084EEF0), the pose's half: the player stopped first
    /// (`StopAnimation(0, 1)`, slot 7 at 0x0084EF23, `playing` the instance before), then the face's level kept (+0x80)
    /// and the rest flag cleared (+0x7D). A face played over a fade does not end it: the snapshot goes on easing out
    /// under the new face. The stop's second argument is set, so whether the face before was playing is returned: its
    /// voice, if it had one, is stopped.
    pub fn play_animation(&mut self, playing: bool, level: i32) -> bool {
        let stopped = self.stop_animation(playing, false);
        self.level = level;
        self.rest_pending = false;
        stopped
    }

    /// The start of the player's `Update` (0x00850FB0) at frame time `now`, `playing` whether the instance is playing:
    /// the time kept (+0x70), the fade's weight ([`fade_weight`] from +0x68, 0 with none), and which pose is put on.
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

    /// `FacialAnimationPlayer::ApplyPose` (0x0084F550) at frame time `at` with the fade's weight `w`: the face's pose,
    /// or the rest pose where `face` is none (its rest argument), with the snapshot times `w` added where `w` is above
    /// 0 (a NaN or 0 or less adds nothing, 0x0084F706 and 0x00850414).
    /// - `shown` is its animatable's answer (slot +0x10 of the object's face interface, the call at 0x0084F56D:
    ///   `Object::MarkDirtyIfShown` 0x00542980, the object's flag word having `SHOWN`
    ///   and not `SUPPRESSED`). Of an object not shown the material and the bones are
    ///   left as they are and nothing becomes the snapshot (the jump at 0x0084F571 passes both), but the tail below
    ///   still runs: a face that finishes on a hidden figure begins its fade from the snapshot it had.
    /// - The emotion weights (0x0084F5DC to 0x0084F96A): the face's, or 0 at rest; plus `w` times the snapshot's; what
    ///   the material was last given.
    /// - Each actor bone bound at or above the player's level (+0x80, 0x0084FAC6; [`bone_takes`]): the face's turn and
    ///   move, or the rest's, the snapshot added ([`HandedBone::with_snapshot`]) where the bone is bound at or above
    ///   the snapshot's level (+0x78), handed to its node (0x008505B5) and kept as the bone's last (0x008505E4 on).
    /// - `snapshot` (its last argument, which `Update` passes as the tick having finished the face): the emotion
    ///   weights and each bone handed become the snapshot, and the fade begins at `at` with the snapshot's level the
    ///   player's (0x008507A0), so a face that runs its length eases out over [`FADE`] as a stopped one does.
    ///
    /// Left: the two bytes `MarkDirtyIfShown` sets on a shown object (+0xDC and +0xDD of the interface, 0x005429A8),
    /// the renderer's mark that its nodes' transforms are to be made again, which Bevy's transform propagation does
    /// every frame.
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
        let add_snapshot = w > 0.0;
        let mut emotions = face.map_or([0.0; EMOTIONS], |f| *f.emotions);
        if add_snapshot {
            for (e, s) in emotions.iter_mut().zip(self.emotions_snapshot) {
                *e += w * s;
            }
        }
        self.emotions_last = emotions;
        if snapshot {
            self.emotions_snapshot = emotions;
        }
        let (level, snapshot_level) = (self.level, self.snapshot_level);
        let face_bones = face.map(|f| f.bones);
        for (i, entry) in self.bones.iter_mut().enumerate() {
            let Some(bound) = entry.level else { continue };
            if !bone_takes(bound, level) {
                continue;
            }
            let mut out = face_bones
                .and_then(|bones| bones.get(i).copied())
                .unwrap_or(HandedBone::REST);
            if add_snapshot && snapshot_level.is_none_or(|l| bone_takes(bound, l)) {
                out = out.with_snapshot(entry.snapshot, w);
            }
            entry.last = out;
            entry.node = out;
            if snapshot {
                entry.snapshot = out;
            }
        }
    }

    /// `GraphicsStructures::Object::ResetHeadBaseNodeToRest` (0x00543410, slot +0x9C of the object's vtable), the
    /// face's half: the node named `headBase` ([`BIND_ROOTS`], the object's slot +0xEC, `GetHeadBaseNodeName`
    /// 0x00543DE0) is looked for from the object's root (`FindRootNodeByName` 0x005426E0) and, where there is one, it
    /// and every node under it are put at rest (`ObjectNode::ResetToRestPose` 0x0055E160, which calls itself on each
    /// child): the FaceFX turn made no turn (+0xF0, `Vector4f(1)` 0x004CC060, the unit w) and the FaceFX move the zero
    /// vector (+0x130), so [`HandedBone::UNSET`]. `under_head_base` says of each actor bone whether its node is one of
    /// those ([`head_base_subtree`]); a bone past its end is not.
    ///
    /// Only the node is written. The player's record of what it handed (`last`), its snapshot and its fade stand, so a
    /// stop after the reset still eases out the pose the bones last had, and the next pose handed puts the node's back.
    ///
    /// Left: the node's animated turn set to its resource's (+0xE0 from the +0x174 resource's +4) and its animated move
    /// zeroed (+0x120), the pose the animation task writes: Bevy's clips write the animated bones every frame and the
    /// app peels the face off the rest (creature/face.rs `restore`), so a bone of the face nothing animates is at its
    /// rest already.
    pub fn reset_head_base_node_to_rest(&mut self, under_head_base: &[bool]) {
        for (entry, _) in self.bones.iter_mut().zip(under_head_base).filter(|(_, under)| **under) {
            entry.node = HandedBone::UNSET;
        }
    }
}
