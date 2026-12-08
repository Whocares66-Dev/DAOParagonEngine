use super::world::{posed, set_rate};
use super::{EPS, HOOK_ID, Record, SyncAlign};
use crate::math::{Quat, Vec3};
use crate::world::World;

/// The distance within which a pose is at its goal (`StepToGoal` 0x007C1880).
pub const GOAL_RADIUS: f32 = 0.1;

/// A node's place as the animation host poses it: the exe's slot +8 (position) and +0xC (rotation) of a node, each
/// asked with the identity (0, 0, 0, 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodePlace {
    pub position: Vec3,
    pub rotation: Quat,
}

impl SyncAlign {
    /// `StepToGoal` (0x007C1880): a pose moved toward its goal at the record's rate times `rate_scale` times `dt`, no
    /// further than the goal, its rotation slerped by the same share of the distance. Within [`GOAL_RADIUS`] of the
    /// goal nothing moves and the rotation is the goal's. Returns (position, rotation, reached).
    pub fn step_to_goal(
        &self,
        dt: f32,
        (pos, rot): (Vec3, Quat),
        (goal_pos, goal_rot): (Vec3, Quat),
        rate_scale: f32,
    ) -> (Vec3, Quat, bool) {
        let rate = self.record().map_or(0.0, |r| r.rate);
        let d = goal_pos - pos;
        let distance = d.length();
        let (mut step, mut out_rot, mut reached) = (0.0, goal_rot, true);
        if distance > GOAL_RADIUS {
            step = (rate * rate_scale * dt).min(distance);
            out_rot = rot.slerp(goal_rot, (step / distance).min(1.0));
            reached = false;
        }
        // The step's direction is `NormalizedXYZ` (0x00462060, CALL 0x007C1984) of the difference `SubHomogeneous`
        // (0x004D4750) makes of the two points: its w is 1 (`NormalizeW` 0x004D4650 on each, then the larger), and
        // `Dot4` (0x004D4950) takes it in, so the length divided by is that of (x, y, z, 1) and a step is shorter than
        // it says (the exe's `Dot4` of w is no 3-D unit vector; `AddHomogeneous` 0x004D46C0 then adds the xyz).
        (pos + normalized_xyz(d) * step, out_rot, reached)
    }

    /// The goal `AdjustRootMotion` (0x007C1B70) walks the root to, from the root's own place `root` (the arguments b
    /// and c), the two nodes of the record (`hook`, the partner's crust hook 3, found afresh at each call through the
    /// partner's model, the record's `partnerNode`; `own_root`, the creature's own root node, the record's
    /// `ownRootNode`), and `facing`, the partner's facing vector (+0x130):
    /// - the position is the partner's hook less the own root node's offset from the root's place, the offset times the
    ///   record's dwarf offset (`hook - dwarf * (own_root - root)`, 0x007C1D5F to 0x007C1DDF);
    /// - the rotation is a yaw only, in degrees, made a quaternion by `Quaternion::FromYawPitchRoll` with no pitch or
    ///   roll: for the attacker `Quaternion::Yaw` (0x004EE310) of the partner's hook less that of the own root node
    ///   plus the root's (0x007C1C86 to 0x007C1CBB); for the other `Vector3::ToAngle` (0x004EE570) of the facing vector
    ///   negated.
    pub fn goal_pose(&self, root: (Vec3, Quat), hook: NodePlace, own_root: NodePlace, facing: Vec3) -> (Vec3, Quat) {
        let default_record = Record::default();
        let r = self.record().unwrap_or(&default_record);
        let yaw = if r.attacker {
            hook.rotation.yaw() - (own_root.rotation.yaw() - root.1.yaw())
        } else {
            (-facing).to_angle()
        };
        let away = own_root.position - root.0;
        (
            hook.position - away * r.dwarf_offset,
            Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
        )
    }

    /// `AdjustRootMotion` (0x007C1B70): the pose the root is given this frame. Once the record has reached its goal the
    /// goal is the pose (re-found each frame, so a partner that moves is followed); until then the root is stepped
    /// toward it ([`step_to_goal`](Self::step_to_goal) at a scale of 1) and the record's reached byte takes the answer.
    pub fn adjust_root_motion(
        &mut self,
        dt: f32,
        root: (Vec3, Quat),
        hook: NodePlace,
        own_root: NodePlace,
        facing: Vec3,
    ) -> (Vec3, Quat) {
        let goal = self.goal_pose(root, hook, own_root, facing);
        if self.record_mut().reached {
            return goal;
        }
        let (position, rotation, reached) = self.step_to_goal(dt, root, goal, 1.0);
        self.record_mut().reached = reached;
        (position, rotation)
    }
}

/// `Math::Vector4f::NormalizedXYZ` (0x00462060) of a difference of two points (w 1): its xyz divided by the length of
/// (x, y, z, 1), `Dot4` (0x004D4950) with the w that `SubHomogeneous` (0x004D4750) gives it. The unit vector it falls
/// back to under a squared length of 1e-6 (the float at 0x00AE7BD4) cannot be reached, the squared length being 1 or
/// more.
fn normalized_xyz(d: Vec3) -> Vec3 {
    let Vec3 { x, y, z } = d;
    let length = (x * x + y * y + z * z + HOMOGENEOUS_W * HOMOGENEOUS_W).sqrt();
    Vec3::new(x / length, y / length, z / length)
}

/// The w of a difference of two points (`NormalizeW` 0x004D4650 makes each 1, `SubHomogeneous` 0x004D4750 keeps the
/// larger).
const HOMOGENEOUS_W: f32 = 1.0;

/// Where `ApplyRootMotion` (0x006A3150) has the creature's controller take it this frame when its sync-align has a rate
/// ([`World::sync_root_pose`](crate::world::World::sync_root_pose)), the exe's goal (`[ESP+0x40]`,
/// 0x006A3485-0x006A34BD) and orientation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncMove {
    /// The place the controller moves it to (`MoveTo`, vtable +0x11C), its z the ground cache's the host puts in
    /// (0x006A3492).
    pub goal: Vec3,
    /// The orientation it is set to (`CCObject::SetOrientation`, 0x006A34F9): `Vector3::FromAngle` (0x004EAE30) of the
    /// stepped rotation's `Quaternion::Yaw` (0x004EE310), the yaw in degrees as the two functions pass it.
    pub orientation: Vec3,
}

impl World {
    /// The part of `CCCreature::ApplyRootMotion` (0x006A3150) that is the sync-align's, for a creature whose record's
    /// rate is not within 1e-6 of 0 (0x006A32AE-0x006A32DA; the host asks first, [`Self::sync_rate_runs`]): `model` is
    /// its model's place and rotation (slots 0x34 and 0x38 of the model object, 0x006A3191, 0x006A31A9), which Paragon
    /// takes to be the creature's own drawn place (the exe sets the model apart from the creature with the slots 0x10
    /// and 0x1C at 0x006A35CC-0x006A35E1; one drawn place stands for both here), `start` the place the root motion left
    /// it (the copy of +0x120 that `RootMotion::Update` 0x00A65ED0 writes its place over at 0x006A3298, `[ESP+0x10]`,
    /// read at 0x006A33C7: the creature's own where the update wrote none) and `orientation` the orientation the root
    /// motion left it (the vector passed to `RootMotion::Update` 0x00A65ED0 at 0x006A3298; its bearing is taken by
    /// `Vector3::ToAngle` at 0x006A33F7, in degrees, and made the goal's turn by `Quaternion::FromYawPitchRoll`).
    /// - A rate above 1e-6 (0x006A32F7-0x006A3324): `AdjustRootMotion` (0x007C1B70, [`SyncAlign::adjust_root_motion`],
    ///   the call at 0x006A3324), which puts the model's "root" node on the bound creature's hook 3, the place the
    ///   creature is moved to.
    /// - A rate below -1e-6 (`IsRateNegative` 0x0069F840, 0x006A3362): `StepToGoal` (0x007C1880, the call at
    ///   0x006A342E) from the model toward the creature's own place and facing at a scale of -1.0 (0x00AE2E00), which a
    ///   negative rate makes a forward step: the pose the creature is moved to.
    ///
    /// None where the record is not bound to a creature whose hook and own "root" the host has given (the nodes'
    /// places).
    pub fn sync_root_pose(
        &mut self,
        owner: u32,
        dt: f32,
        model: (Vec3, Quat),
        start: Vec3,
        orientation: Vec3,
    ) -> Option<SyncMove> {
        let record = self.sync_align(owner)?.record()?;
        let (rate, bound) = (record.rate, record.creature?);
        let place_of = |w: &Self, creature: u32| -> Option<NodePlace> {
            let c = posed(w, creature)?;
            let (at, &(_, position)) = c.crust_nodes.iter().enumerate().find(|(_, (id, _))| *id == HOOK_ID)?;
            Some(NodePlace {
                position,
                rotation: c.crust_turns.get(at).copied().unwrap_or(Quat::IDENTITY),
            })
        };
        let root_of = |w: &Self, creature: u32| -> Option<NodePlace> {
            let (position, rotation) = posed(w, creature)?.root_node?;
            Some(NodePlace { position, rotation })
        };
        let (goal, rotation) = if rate > EPS {
            let (hook, own_root) = (place_of(self, bound)?, root_of(self, owner)?);
            // The bound creature's orientation (+0x130 of the record's creature, 0x007C1BD6-0x007C1BDA).
            let facing_vector = self.place(bound)?.orientation;
            self.part_mut::<SyncAlign>(owner)?
                .adjust_root_motion(dt, model, hook, own_root, facing_vector)
        } else if rate < -EPS {
            let to = (start, Quat::from_yaw_pitch_roll(orientation.to_angle(), 0.0, 0.0));
            let (goal, rotation, _) = self.sync_align(owner)?.step_to_goal(dt, model, to, REVERSE_SCALE);
            (goal, rotation)
        } else {
            return None;
        };
        Some(SyncMove {
            goal,
            orientation: Vec3::from_angle(rotation.yaw()),
        })
    }

    /// Whether a creature's sync-align holds a rate the root motion carries out (0x006A32BA-0x006A32DA: a record whose
    /// rate is more than 1e-6 from 0, in either direction).
    pub fn sync_rate_runs(&self, owner: u32) -> bool {
        self.sync_align(owner)
            .and_then(|s| s.record())
            .is_some_and(|r| r.rate.abs() > EPS)
    }

    /// The end of the sync part of `ApplyRootMotion` for a negative rate (0x006A34FE-0x006A35B0,
    /// 0x006A35E3-0x006A35EF): after the creature has been moved and turned, the model is stepped again (`StepToGoal`,
    /// the call at 0x006A35AB) from where it is toward the place the root motion left (`start`, `[ESP+0x10]` read at
    /// 0x006A3532: the creature's place at the start of the frame where `RootMotion::Update` 0x00A65ED0 wrote none)
    /// with the ground's z `ground_z` (0x006A3524-0x006A352A) and the bearing of `orientation`, the orientation the
    /// root motion left (`Vector3::ToAngle`, 0x006A3574), at a scale of -1.0; where it has arrived the rate is set to 0
    /// (`SyncAlign::SetRate(0)`, the call at 0x006A35EF), which ends the reverse. Nothing for a rate not negative.
    pub fn sync_reverse_step(
        &mut self,
        owner: u32,
        dt: f32,
        model: (Vec3, Quat),
        start: Vec3,
        ground_z: f32,
        orientation: Vec3,
    ) {
        let Some(sync) = self.sync_align(owner).filter(|s| s.is_rate_negative()) else {
            return;
        };
        let to = (
            Vec3::new(start.x, start.y, ground_z),
            Quat::from_yaw_pitch_roll(orientation.to_angle(), 0.0, 0.0),
        );
        let (_, _, reached) = sync.step_to_goal(dt, model, to, REVERSE_SCALE);
        if reached {
            set_rate(self, owner, 0.0);
        }
    }
}

/// The scale of the reverse's steps (`StepToGoal`'s float argument, -1.0, the float at 0x00AE2E00 pushed at 0x006A33E5
/// and 0x006A3560).
const REVERSE_SCALE: f32 = -1.0;
