//! `CProjectile`: an arrow's ray and stop, the flight, the launch angle, a miss's scatter.

use crate::game::effects::projectiles;
use crate::math::{Quat, Vec3};

mod collision;
mod flight;
mod launch;

pub use collision::{
    ARROW_MASK, ARROW_SWEEP_BEYOND_SPACE, ArrowStop, Roll, SILENT_SURFACE, Struck, arrow_stopped_by, arrow_sweep_skip,
    struck_by_static_ray, stuck_depth,
};
pub use launch::{launch_angle, scatter_miss_aim};

/// script.ldf's `COMBAT_RESULT_BLOCKED`: the only writer is an arrow's sweep (0x007E94AB).
pub const RESULT_BLOCKED: i32 = 5;

/// The fourth of the results `CProjectile`'s arrival (0x007E90B0) strikes no target for, beside none (0), a miss
/// ([`RESULT_MISS`](crate::game::combat::attack::RESULT_MISS)) and a block ([`RESULT_BLOCKED`]); an impact sounds
/// nothing for it either (`crate::audio::materials`).
pub const RESULT_NO_TARGET: i32 = 8;

/// The most a projectile flies (+0x468 over 1000 m, 0x00AEBC00): it is then removed with no impact (0x007E9630).
pub const LONGEST_FLIGHT: f32 = 1000.0;

/// A projectile in flight, the one model of every `CProjectile` (0x007E9170, DAOLib dev/EFFECTS.md, "Flight
/// integration"): a bow's arrow, a spell's bolt, a trap's or a ballista's shot, a script's. The first update after the
/// release launches it (0x007E80E0: the velocity is `InitialSpeed` x the way to the aim, or the held model's forward
/// axis for one its owner held, [`Flying::held_in`]; nothing moves). Each later one sets the velocity, moves the
/// position by it x dt (to the aim where that is nearer than the step), sweeps the step against the level and ends the
/// flight on a hit, a step under a micron, or, for a straight flight, within 1 cm of its aim. A straight flight
/// (`Simulation`
/// 0) re-reads its aim each update and runs at the row's speed ([`super::ability::Flight::step`]), a homing polyline; a
/// ballistic one
///    (`Simulation` 1) flies the arc solved at its launch (`launch_angle`), gaining the fall; it ends clamped onto its
///    aim or swept. One flown over 1000 m the host removes before its next update ([`Flying::flown_too_far`],
///    0x007E9630). The host supplies the aim and the ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flying {
    pub at: Vec3,
    /// The velocity (+0x450), m/s: its length is the running speed, its direction the model's.
    pub velocity: Vec3,
    /// The distance flown (+0x468), added after a step's sweep.
    pub flown: f32,
    /// `FireProjectile`'s `bWideAngle` (+0x4B9): a ballistic launch takes the high arc. The constructor clears it
    /// (0x007E8550).
    pub wide_angle: bool,
    /// The model's forward axis (its orientation's Y): the velocity's direction at the launch and after each update
    /// that does not end the flight (0x007E9170 turns the model along it), zero until launched unless a miss has turned
    /// it ([`scatter_miss_aim`]), which the launch then keeps.
    heading: Vec3,
    launched: bool,
    /// A ballistic launch whose arc cannot reach the aim: marked for removal at the launch (0x007E6850), never flown.
    unreachable: bool,
    /// The world turn of the model its owner held it in, at the release ([`Self::held_in`]): `Launch` (0x007E80E0)
    /// takes it for the model's in place of `GetLaunchRotation`'s, and it stays the model's ([`Self::rotation`]) until
    /// a miss's scatter or an update that flies on turns the model again, which clears it.
    held: Option<Quat>,
}

impl Flying {
    /// A projectile held at `at`, to be launched by its first update.
    pub fn new(at: Vec3) -> Self {
        Self {
            at,
            velocity: Vec3::ZERO,
            flown: 0.0,
            wide_angle: false,
            heading: Vec3::ZERO,
            launched: false,
            unreachable: false,
            held: None,
        }
    }

    /// The same, released from a model its owner held, whose world turn is `turn` (the hold node's: `AttachToHoldNode`
    /// 0x007E6F70 makes the model the node's child with no turn of its own). `CProjectile::Launch` (0x007E80E0) with an
    /// owner found (+0x4BC, `GetObjectById` at 0x007E816F) and a model reads the model's world place and turn (its
    /// slots 0x34 and 0x38, 0x007E819D and 0x007E81AB), detaches it from the hold node (slot 0xF8, 0x007E81B8) and sets
    /// both as its own (0x007E81CD, 0x007E81D9): `GetLaunchRotation` (0x007E7F20) is not run, so the flight leaves
    /// along the turn's y axis and a ballistic arc is neither solved nor found out of reach. With no owner (a script's
    /// projectile) the launch takes the source and `GetLaunchRotation` instead (0x007E81E0 to 0x007E8217).
    ///
    /// Left: an owner whose model has no hold node (`GetCasterHoldNode` 0x007E6DA0 answers 0, which the branch at
    /// 0x007E818F does not test: it tests the projectile's own model). The exe takes that model's place and turn all
    /// the same, where `AttachToHoldNode` left it unattached: at its source (+0x4D0, 0x007E705D) with the turn it was
    /// made with, neither of which this function writes or Paragon keeps. The hosts fly such a one from a place above
    /// its owner's feet by `GetLaunchRotation` (`crate::game::swing::ARROW_LAUNCH_HEIGHT`, a cast's start); a straight
    /// flight is turned to its aim by its next update either way.
    pub fn held_in(mut self, turn: Quat) -> Self {
        self.held = Some(turn);
        self
    }

    /// A projectile released from a hold node at `node` turned by `turn` (the node's world place and rotation), its
    /// model put `offset` along the node's z (`AttachToHoldNode` 0x007E6F70,
    /// [`crate::game::effects::projectiles::attach_to_hold_node`]): `Launch` (0x007E80E0) takes the model's world place
    /// (slot 0x34, 0x007E819D; `SetPosition` 0x007E81CD) and turn ([`Self::held_in`]).
    pub fn released_from(node: Vec3, turn: Quat, offset: f32) -> Self {
        Self::new(node + turn.rotate(projectiles::attach_to_hold_node(offset))).held_in(turn)
    }

    /// The same, asking for the high arc where a ballistic launch has two (`FireProjectile`'s `bWideAngle`).
    pub fn with_wide_angle(mut self, wide_angle: bool) -> Self {
        self.wide_angle = wide_angle;
        self
    }

    /// The model's forward axis (its orientation's Y, `GetYAxis` of `GetModelRotation` 0x007E6D80): the flight's
    /// direction, zero before the launch unless a miss's scatter has turned it ([`scatter_miss_aim`]).
    pub fn heading(&self) -> Vec3 {
        self.heading
    }

    /// The model's turn (`GetModelRotation` 0x007E6D80, the orientation the flight gives it):
    /// `Quaternion::FromYawPitchRoll` of the heading's `ToAngle` and `Elevation`, no roll, as each update that flies on
    /// sets it (0x007E95E0 to 0x007E95FA) and the launch sets it from the way to the aim (`GetLaunchRotation`
    /// 0x007E7F20) or a miss's scatter from the way to its destination (`ScatterMissAim` 0x007E79BC), so its Y axis is
    /// [`Self::heading`]. One launched from its owner's hold with no scatter has the held model's own turn, roll and
    /// all (`SetModelRotation` at 0x007E81D9, [`Self::held_in`]), until an update that flies on turns it. None before
    /// the launch and any scatter, when the model keeps the turn it was made with.
    pub fn rotation(&self) -> Option<Quat> {
        if self.launched
            && let Some(held) = self.held
        {
            return Some(held);
        }
        (self.heading != Vec3::ZERO)
            .then(|| Quat::from_yaw_pitch_roll(self.heading.to_angle(), self.heading.elevation(), 0.0))
    }

    /// Whether its first update has launched it (+0x440, which `UpdateFlying` tests at its start: unset, it calls
    /// `Launch` 0x007E80E0 and returns, 0x007E918A).
    pub fn launched(&self) -> bool {
        self.launched
    }

    /// The running speed (the velocity's length).
    pub fn speed(&self) -> f32 {
        Vec3::ZERO.distance(self.velocity)
    }

    /// Whether it is to be removed with no impact: a ballistic launch out of range ([`Self::unreachable`]), or flown
    /// over [`LONGEST_FLIGHT`] ([`Self::flown_too_far`]).
    pub fn lost(&self) -> bool {
        self.unreachable || self.flown_too_far()
    }

    /// The test `CProjectile::Update` (0x007E9630) makes at its start, before the state's update: the distance flown
    /// (+0x468) over [`LONGEST_FLIGHT`] (0x007E9633..0x007E9644: `FCOMP` with the double at 0x00AEBC00, `TEST AH,0x41 /
    /// JNZ` skipping on a tie, below or a NaN). The exe then begins the cessation (`BeginCessation` 0x007E6B40, state
    /// 4) and runs that state in place of the flight (the jump table at 0x007E9659): no step, no sweep and no `Arrive`,
    /// so no impact. The host asks this before each update of a projectile in flight and removes it, so the step that
    /// carries it past 1000 m is flown, swept and may arrive as any other.
    ///
    /// Left to the drawing: the exe's projectile is not gone at once but fades over its cessation (state 4,
    /// `UpdateCessation` 0x007E6CB0, the case at 0x007E9686), and one that arrived on the step past 1000 m (state 3,
    /// `UpdateImpactTimer` 0x007E6C60, the case at 0x007E9673) has its stay cut short by the same test. Neither raises
    /// an event, and both play on a model 1000 m of flight from where it left; the hosts remove the one in flight at
    /// once and let an arrived one stay its `ImpactTimeout`.
    pub fn flown_too_far(&self) -> bool {
        self.flown > LONGEST_FLIGHT
    }

    /// Whether its launch found no arc to its aim and marked it for removal (`MarkForRemoval` 0x007E6850 from `Launch`
    /// 0x007E80E0, or from [`scatter_miss_aim`]): the launch's update answers it arrived, and the host removes it with
    /// no impact.
    pub fn unreachable(&self) -> bool {
        self.unreachable
    }
}
