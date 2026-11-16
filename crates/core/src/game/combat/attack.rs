//! The attack command, the scripts' side (milestone S5; DAOLib dev/COMBAT.md, "The attack
//! command", read in the exe): one `CommandAttack` is one swing. The engine does not resolve the
//! blow: once the attacker is in reach and facing its target it runs `EVENT_TYPE_COMMAND_PENDING`
//! at once on the attacker's script, where `rules_core` (`Combat_HandleCommandAttack`) rolls each
//! hand and hands the results back with `SetAttackResult` (691), the swing's time with
//! `SetAttackDuration` (353). The swing played, its impact sends the attacker
//! `EVENT_TYPE_ATTACK_IMPACT` per hand, whose handler fetches the damage with
//! `GetAttackImpactDamageEffect` (695) and applies it. The host walks, turns and plays the swing
//! ([`attack_pending`] and [`attack_impact`] are its calls); the records are kept here.

use crate::game::combat::ability::Flight;
use crate::game::effects::{EFFECT, EffectData};
use crate::math::{Quat, Vec2, Vec3};
use crate::scripting::commands::{
    GET_ATTACK_IMPACT_DAMAGE_EFFECT, SET_AIM_LOOP_DURATION, SET_ATTACK_DURATION, SET_ATTACK_RESULT,
};
use crate::scripting::events::{EventData, Queued};
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::{EngineData, World};

/// script.ldf's `EVENT_TYPE_COMMAND_PENDING` and `EVENT_TYPE_ATTACK_IMPACT`.
pub const COMMAND_PENDING: i32 = 35;
pub const ATTACK_IMPACT: i32 = 29;

/// script.ldf's `COMBAT_RESULT_MISS` and `COMBAT_RESULT_DEATHBLOW`.
pub const RESULT_MISS: i32 = 3;
pub const RESULT_DEATHBLOW: i32 = 4;

/// script.ldf's `COMMAND_FAILED` and `COMMAND_FAILED_TARGET_DESTROYED`.
pub const FAILED: i32 = -1;
pub const TARGET_DESTROYED: i32 = -7;

/// A creature's personal space where its appearance row gives none: `CAppearance::SizeFromAprBase` (0x00748A40) reads
/// apr_base's `PerSpace` over this default (`MOV [ESP + local_4], 0x3f19999a`, 0.6) and keeps it where the cell is not found
/// (`CRules::GetFloat` writes only what it finds, and nothing with no rules object).
pub const APPEARANCE_RADIUS: f32 = 0.6;

/// What melee reach adds to both personal spaces, between centres (the exe's slot 33,
/// `0x006A3D00`; DAOLib dev/TURN_BASED.md, "How close a melee attack strikes from").
pub const MELEE_REACH: f32 = 1.2;

/// The most a ranged attack's range is (`0x0069F330`, DAOLib dev/TURN_BASED.md), metres.
pub const RANGED_CAP: f32 = 60.0;

pub(crate) use crate::TABLE_APPEARANCE;

/// script.ldf's `COMBAT_RESULT_BLOCKED`: the only writer is an arrow's sweep (0x007E94AB).
pub const RESULT_BLOCKED: i32 = 5;

/// The fourth of the results `CProjectile`'s arrival (0x007E90B0) strikes no target for, beside none (0), a miss
/// ([`RESULT_MISS`]) and a block ([`RESULT_BLOCKED`]); an impact sounds nothing for it either
/// (`crate::audio::materials`).
pub const RESULT_NO_TARGET: i32 = 8;

/// The mask of an arrow's or bolt's static ray (0x007E8C10, DAOLib dev/COMBAT.md, "An arrow's flight, and where BLOCKED
/// comes from"): Placeables 0x4, StaticGeometry 0x20, or 0x1000. prj_base rows 1 and 3 have StaticCollisions 1 and
/// DynamicCollisions 0, so no other test runs.
pub const ARROW_MASK: u32 = 0x1024;

/// What an arrow's ray met under [`ARROW_MASK`], as the classifier (0x00648B70) splits it: a wall (static geometry), or an
/// object (a placeable shape with an actor id). A wall's `surface` is the row of `sound_geometry_mat_types` whose impact the
/// sweep plays there (0x007E67F0, from 0x007E8CCE): the hit record's +0x28, which the world's ray (0x00648C60) copies from
/// 0x0081C4F0 (the level actor record's fourth word); none when the shape's mask has 0x1000 (the record's +0x24, the
/// shape's groups mask), which plays nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Struck {
    Wall { surface: Option<i32> },
    Object(u32),
}

/// The group bit of a shape whose wall plays no surface sound (the record's +0x24, tested by 0x007E67F0).
pub const SILENT_SURFACE: u32 = 0x1000;

/// What an arrow's static ray (0x007E8C10) makes of the shape it met, `bits0` its groups, `owner` its object's id and
/// `sound` its surface row: `World::ClassifyHit` (0x00648B70, [`crate::input::pick::classify`]) kinds it, an object (kind
/// 2) is struck as that object, the ground (kind 1) is a wall, and a hit of neither kind is no stop: SweepCollision takes
/// only kinds 1 and 2. A wall's surface is none for a shape with [`SILENT_SURFACE`].
pub fn struck_by_static_ray(bits0: u32, owner: Option<u32>, sound: i32) -> Option<Struck> {
    use crate::input::pick::{Met, classify};
    match classify(bits0, owner, [0.0; 3]) {
        Met::Object(id) => Some(Struck::Object(id)),
        Met::Ground { .. } => Some(Struck::Wall {
            surface: (bits0 & SILENT_SURFACE == 0).then_some(sound),
        }),
        Met::Other => None,
    }
}

/// Where an arrow stopped, the game's coordinates, and what it stuck in: the host draws it there for `ImpactTimeout` (3 s).
/// `object` is none for a wall: the engine's wall hit writes no id (a defect, see [`block_arrow`]). `surface` is the wall's
/// sound row when it plays one ([`Struck::Wall`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowStop {
    /// Where the ray met the shape: the surface sound's place (0x007E8CCE).
    pub point: Vec3,
    /// Where the projectile sits: the contact moved along its forward axis by part of its model's length ([`stuck_depth`]).
    pub stuck: Vec3,
    pub object: Option<u32>,
    pub surface: Option<i32>,
}

/// The seam for shields: whether a thing the ray met stops the arrow. The engine's rule (0x007E8CF9 compares with the id at +0x4C0, the target's,
/// and its JZ 0x007E8CFF skips the stop; 0x007E8D01 the same with the caster's at +0x4BC): a wall
/// does; an object does when its id is neither the target's nor the shooter's. What makes a vanilla shield hittable is
/// UNREAD: every shield's `.phy` is a lone GOB with no shapes and a body's capsules are outside the mask (COMBAT.md). The
/// leads: whether a held item's `CrustHook1` enters the wearer's crust map (0x00562E00, 0x00544CB0), moving the arrow's aim
/// from the chest to the shield; and who calls `PhysicsActor` slots 22 to 24 (0x0081E5F0), which rewrite a shape's mask.
/// Whatever the answer is, it lands here (the aim point) and in the host's classification of what the ray met.
pub fn arrow_stopped_by(struck: Struck, shooter: u32, target: u32) -> bool {
    match struck {
        Struck::Wall { .. } => true,
        Struck::Object(id) => id != target && id != shooter,
    }
}

/// The 1.2 m past the caster's personal space an arrow flies before its static test runs (the double at 0xAFEBC0, added at
/// 0x007E6A4D).
pub const ARROW_SWEEP_BEYOND_SPACE: f32 = 1.2;

/// The distance an arrow must have flown before its static test runs (`CProjectile::IsInsideCasterSpace` 0x007E6A10, DAOLib
/// dev/COMBAT.md:154), asked at each sweep (0x007E8C10): the caster (+0x4BC) found as a creature (`GetCreatureById` at
/// 0x007E6A38), its personal space now (slot 0x9C, apr_base `PerSpace`, read at each call: 0x007E6A45, compared at 0x007E6A68)
/// plus 1.2 m; none (0) where
/// the caster is gone or not a creature (`JZ` 0x007E6A3F: not inside, so the sweep runs from the first step). A `Simulation` row
/// never skips ([`Flying::update`]).
pub fn arrow_sweep_skip(f: &Functions<'_>, caster: u32) -> f32 {
    match f.world.get(caster) {
        Some(o) if o.kind == crate::world::ObjectType::Creature => per_space(f, caster) + ARROW_SWEEP_BEYOND_SPACE,
        _ => 0.0,
    }
}

/// The ground a ballistic flight falls on, the three floats at 0x00C11840 (0, 0, -9.81: read 2026-11-02), m/s². A `Simulation`
/// row's velocity gains `Mass` x this x dt (0x007E9170); the mass scales the fall, it is not a force.
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);

/// A flight ends within this of its destination (0x00B23A4C, 0.01 m), and a step shorter than [`SHORTEST_STEP`] ends it too.
const ARRIVED_WITHIN: f32 = 0.01;
const SHORTEST_STEP: f32 = 1e-6;

/// The most a projectile flies (+0x468 over 1000 m, 0x00AEBC00): it is then removed with no impact (0x007E9630).
pub const LONGEST_FLIGHT: f32 = 1000.0;

/// A projectile in flight, the one model of every `CProjectile` (0x007E9170, DAOLib dev/EFFECTS.md, "Flight integration"):
/// a bow's arrow, a spell's bolt, a trap's or a ballista's shot, a script's. The first update after the release launches it
/// (0x007E80E0: the velocity is `InitialSpeed` x the way to the aim, or the held model's forward axis for one its owner held,
/// [`Flying::held_in`]; nothing moves). Each later one sets the velocity, moves
/// the position by it x dt (to the aim where that is nearer than the step), sweeps the step against the level and ends the
/// flight on a hit, a step under a micron, or, for a straight flight, within 1 cm of its aim. A straight flight (`Simulation`
/// 0) re-reads its aim each update and runs at the row's speed ([`Flight::step`]), a homing polyline; a ballistic one
/// (`Simulation` 1) flies the arc solved at its launch (`launch_angle`), gaining the fall; it ends clamped onto its aim or
/// swept. One flown over 1000 m the host removes before its next update ([`Flying::flown_too_far`], 0x007E9630). The host supplies
/// the aim and the ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flying {
    pub at: Vec3,
    /// The velocity (+0x450), m/s: its length is the running speed, its direction the model's.
    pub velocity: Vec3,
    /// The distance flown (+0x468), added after a step's sweep.
    pub flown: f32,
    /// `FireProjectile`'s `bWideAngle` (+0x4B9): a ballistic launch takes the high arc. The constructor clears it (0x007E8550).
    pub wide_angle: bool,
    /// The model's forward axis (its orientation's Y): the velocity's direction at the launch and after each update that does
    /// not end the flight (0x007E9170 turns the model along it), zero until launched unless a miss has turned it
    /// ([`scatter_miss_aim`]), which the launch then keeps.
    heading: Vec3,
    launched: bool,
    /// A ballistic launch whose arc cannot reach the aim: marked for removal at the launch (0x007E6850), never flown.
    unreachable: bool,
    /// The world turn of the model its owner held it in, at the release ([`Self::held_in`]): `Launch` (0x007E80E0) takes it
    /// for the model's in place of `GetLaunchRotation`'s, and it stays the model's ([`Self::rotation`]) until a miss's scatter
    /// or an update that flies on turns the model again, which clears it.
    held: Option<Quat>,
}

/// Gravity as the double `ComputeLaunchAngle` multiplies the mass by (0xC0239EB860000000 at 0x00B23A80, -9.81 as a float
/// widened).
const LAUNCH_GRAVITY: f64 = -9.810_000_419_616_7;
/// The factor to degrees `ComputeLaunchAngle` ends with (the FMUL at 0x007E7EAB by the double 0x404CA5DDA0000000 at 0x00AF0E50: the float 57.295826,
/// not exactly 180/pi).
const LAUNCH_DEGREES: f64 = 57.29582595825195;
/// The horizontal distance at or under which `ComputeLaunchAngle` gives up on an arc, tested before the discriminant (0x007E7D9A; the float 0x358637BD at 0x00B23A64).
const LAUNCH_MIN_HORIZONTAL: f32 = 1e-6;

/// The launch angle of a ballistic shot, in degrees (`CProjectile::ComputeLaunchAngle`, 0x007E7CF0; DAOLib dev/EFFECTS.md,
/// "Flight integration"): `speed` is `InitialSpeed`, `mass` the row's, `x` the horizontal distance to the aim and `y` its height
/// above the projectile. A horizontal distance of 1e-6 or less is tested first (`JNZ` 0x007E7D9A to 0x007E7F00) and answers the
/// angle's starting 0 (`FLDZ / FSTP [ESP+0x14]` at 0x007E7CF9) with no removal, as does a distance not a number (the
/// unordered compare takes the `JNZ`). Then disc = v^4 - g (g x^2 - 2 y v^2) with g = -9.81 `mass` rounded to a float
/// (0x007E7DB6), worked by the float unit wide: v^4 `pow`'s (0x007E7DCC) as a float, g x and v^2 kept as doubles (0x007E7DBE,
/// 0x007E7E29), the whole rounded to a float once (0x007E7DF9). None where disc <= 0 or is not a number (`JNZ` 0x007E7E0C: the
/// aim is out of range, the projectile marked for removal). The two angles are |atan((v^2 + sqrt(disc)) / (g x))| and
/// |atan((v^2 - sqrt(disc)) / (g x))|, each quotient rounded to a float before its `atan` (0x007E7E35, 0x007E7E64), the divide
/// by 0 of a row of no mass left to the float unit (0x007E7E31), the smaller
/// answered unless `wide` (+0x4B9), the larger then; the compare's unordered answer is the minus root's either way
/// (0x007E7E9A; for `wide`, 0x007E7EBE's `TEST AH,0x5 / JNP` at 0x007E7EC1 takes the plus root only when the minus is strictly
/// below it).
pub fn launch_angle(speed: f32, mass: f32, x: f32, y: f32, wide: bool) -> Option<f32> {
    if x <= LAUNCH_MIN_HORIZONTAL || x.is_nan() {
        return Some(0.0);
    }
    // No guard for a mass of 0: the divides by g x below are the float unit's (0x007E7E31).
    let g = (f64::from(mass) * LAUNCH_GRAVITY) as f32;
    let gx = f64::from(x) * f64::from(g);
    let v = f64::from(speed);
    let v2 = v * v;
    let v4 = v.powi(4) as f32;
    // The rise is doubled by `FADD ST0, ST0` (0x007E7DE5).
    let rise = f64::from(y) + f64::from(y);
    let disc = (f64::from(v4) - (f64::from(x) * gx - rise * v2) * f64::from(g)) as f32;
    if disc <= 0.0 || disc.is_nan() {
        return None;
    }
    let root = f64::from(disc.sqrt());
    // `_CIatan` works the rounded quotient wide and its answer is rounded to a float (0x007E7E42, 0x007E7E71).
    let angle = |quotient: f64| (f64::from(quotient as f32).atan() as f32).abs();
    let plus = angle((v2 + root) / gx);
    let minus = angle((v2 - root) / gx);
    let chosen = if wide {
        if minus < plus { plus } else { minus }
    } else if minus <= plus || plus.is_nan() || minus.is_nan() {
        minus
    } else {
        plus
    };
    Some((f64::from(chosen) * LAUNCH_DEGREES) as f32)
}

type Ray<'a> = &'a mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>;

/// The C runtime's `rand()` (0x008E6A8E, `Randoms::crt_rand`), which a stop draws once (0x007E6A90); [`stuck_depth`] takes
/// it modulo 100, so the script's `Random` stream is left where it stood.
pub type Roll<'a> = &'a mut dyn FnMut() -> u32;

/// How far into what it hit a stopped projectile sits, along its forward axis (`CProjectile::ComputeStuckPosition`,
/// 0x007E6A80): `length` (+0x46C, the model's length, `LoadModel` 0x007E7390) x (0.75 - 0.25 x `roll` / 100), `roll` being
/// `rand() % 100`: half to three quarters of the model, a little different each time. The x87 works the part held back in
/// extended precision, `roll` / 100 x 0.25 x `length` + 0.25 x `length`, rounding it to a float once (0x007E6AD5) before the
/// subtraction (0x007E6AE3).
pub fn stuck_depth(length: f32, roll: u32) -> f32 {
    let length64 = f64::from(length);
    let fraction = f64::from(roll % STUCK_ROLL_RANGE) / STUCK_ROLL_SCALE;
    let held_back = (STUCK_SHARE * fraction * length64 + STUCK_SHARE * length64) as f32;
    (length64 - f64::from(held_back)) as f32
}

/// What `rand()` is taken modulo in [`stuck_depth`] (the immediate 0x64 moved into ECX at 0x007E6A96 for the `IDIV` at
/// 0x007E6A9B).
const STUCK_ROLL_RANGE: u32 = 100;
/// What `rand() % 100` is divided by in [`stuck_depth`] (the double 100.0 at 0x00AED110, `FDIV` at 0x007E6AB3).
const STUCK_ROLL_SCALE: f64 = 100.0;
/// The share of the length both terms of [`stuck_depth`]'s held-back part take (the double 0.25 at 0x00AE7FE8, loaded at
/// 0x007E6ABD).
const STUCK_SHARE: f64 = 0.25;

/// `v` with each component divided by `s`: a division of each, not `Vector3::DivideScalar`'s product with the reciprocal.
fn divided(v: Vec3, s: f32) -> Vec3 {
    Vec3::new(v.x / s, v.y / s, v.z / s)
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
    /// 0x007E6F70 makes the model the node's child with no turn of its own). `CProjectile::Launch` (0x007E80E0) with an owner
    /// found (+0x4BC, `GetObjectById` at 0x007E816F) and a model reads the model's world place and turn (its slots 0x34 and
    /// 0x38, 0x007E819D and 0x007E81AB), detaches it from the hold node (slot 0xF8, 0x007E81B8) and sets both as its own
    /// (0x007E81CD, 0x007E81D9): `GetLaunchRotation` (0x007E7F20) is not run, so the flight leaves along the turn's y axis
    /// and a ballistic arc is neither solved nor found out of reach. With no owner (a script's projectile) the launch
    /// takes the source and `GetLaunchRotation` instead (0x007E81E0 to 0x007E8217).
    ///
    /// Left: an owner whose model has no hold node (`GetCasterHoldNode` 0x007E6DA0 answers 0, which the branch at
    /// 0x007E818F does not test: it tests the projectile's own model). The exe takes that model's place and turn all the
    /// same, where `AttachToHoldNode` left it unattached: at its source (+0x4D0, 0x007E705D) with the turn it was made
    /// with, neither of which this function writes or Paragon keeps. The hosts fly such a one from a place above its
    /// owner's feet by `GetLaunchRotation` (`crate::game::swing::ARROW_LAUNCH_HEIGHT`, a cast's start); a straight flight is turned to its aim by
    /// its next update either way.
    pub fn held_in(mut self, turn: Quat) -> Self {
        self.held = Some(turn);
        self
    }

    /// A projectile released from a hold node at `node` turned by `turn` (the node's world place and rotation), its model
    /// put `offset` along the node's z (`AttachToHoldNode` 0x007E6F70, [`crate::game::effects::projectiles::attach_to_hold_node`]):
    /// `Launch` (0x007E80E0) takes the model's world place (slot 0x34, 0x007E819D; `SetPosition` 0x007E81CD) and turn
    /// ([`Self::held_in`]).
    pub fn released_from(node: Vec3, turn: Quat, offset: f32) -> Self {
        Self::new(node + turn.rotate(crate::game::effects::projectiles::attach_to_hold_node(offset))).held_in(turn)
    }

    /// The same, asking for the high arc where a ballistic launch has two (`FireProjectile`'s `bWideAngle`).
    pub fn with_wide_angle(mut self, wide_angle: bool) -> Self {
        self.wide_angle = wide_angle;
        self
    }

    /// The model's forward axis (its orientation's Y, `GetYAxis` of `GetModelRotation` 0x007E6D80): the flight's direction, zero
    /// before the launch unless a miss's scatter has turned it ([`scatter_miss_aim`]).
    pub fn heading(&self) -> Vec3 {
        self.heading
    }

    /// The model's turn (`GetModelRotation` 0x007E6D80, the orientation the flight gives it): `Quaternion::FromYawPitchRoll`
    /// of the heading's `ToAngle` and `Elevation`, no roll, as each update that flies on sets it (0x007E95E0 to 0x007E95FA) and
    /// the launch sets it from the way to the aim (`GetLaunchRotation` 0x007E7F20) or a miss's scatter from the way to its
    /// destination (`ScatterMissAim` 0x007E79BC), so its Y axis is [`Self::heading`]. One launched from its owner's hold with
    /// no scatter has the held model's own turn, roll and all (`SetModelRotation` at 0x007E81D9, [`Self::held_in`]), until an
    /// update that flies on turns it. None before the launch and any scatter, when the model keeps the turn it was made with.
    pub fn rotation(&self) -> Option<Quat> {
        if self.launched
            && let Some(held) = self.held
        {
            return Some(held);
        }
        (self.heading != Vec3::ZERO)
            .then(|| Quat::from_yaw_pitch_roll(self.heading.to_angle(), self.heading.elevation(), 0.0))
    }

    /// Whether its first update has launched it (+0x440, which `UpdateFlying` tests at its start: unset, it calls `Launch`
    /// 0x007E80E0 and returns, 0x007E918A).
    pub fn launched(&self) -> bool {
        self.launched
    }

    /// The running speed (the velocity's length).
    pub fn speed(&self) -> f32 {
        Vec3::ZERO.distance(self.velocity)
    }

    /// Whether it is to be removed with no impact: a ballistic launch out of range ([`Self::unreachable`]), or flown over
    /// [`LONGEST_FLIGHT`] ([`Self::flown_too_far`]).
    pub fn lost(&self) -> bool {
        self.unreachable || self.flown_too_far()
    }

    /// The test `CProjectile::Update` (0x007E9630) makes at its start, before the state's update: the distance flown
    /// (+0x468) over [`LONGEST_FLIGHT`] (0x007E9633..0x007E9644: `FCOMP` with the double at 0x00AEBC00, `TEST AH,0x41 /
    /// JNZ` skipping on a tie, below or a NaN). The exe then begins the cessation (`BeginCessation` 0x007E6B40, state 4)
    /// and runs that state in place of the flight (the jump table at 0x007E9659): no step, no sweep and no `Arrive`, so no
    /// impact. The host asks this before each update of a projectile in flight and removes it, so the step that carries
    /// it past 1000 m is flown, swept and may arrive as any other.
    ///
    /// Left to the drawing: the exe's projectile is not gone at once but fades over its cessation (state 4,
    /// `UpdateCessation` 0x007E6CB0, the case at 0x007E9686), and one that arrived on the step past 1000 m (state 3,
    /// `UpdateImpactTimer` 0x007E6C60, the case at 0x007E9673) has its stay cut short by the same test. Neither raises an
    /// event, and both play on a model 1000 m of flight from where it left; the hosts remove the one in flight at once and
    /// let an arrived one stay its `ImpactTimeout`.
    pub fn flown_too_far(&self) -> bool {
        self.flown > LONGEST_FLIGHT
    }

    /// Whether its launch found no arc to its aim and marked it for removal (`MarkForRemoval` 0x007E6850 from `Launch`
    /// 0x007E80E0, or from [`scatter_miss_aim`]): the launch's update answers it arrived, and the host removes it with no
    /// impact.
    pub fn unreachable(&self) -> bool {
        self.unreachable
    }

    /// One update of `dt` seconds toward `aim`: the launch on the first, then the velocity, the move and the sweep. `skip` is the
    /// caster's `PerSpace` + 1.2 ([`arrow_sweep_skip`]), the distance flown before the static test runs, which a ballistic
    /// row never skips (0x007E6A10); the sweep runs only for a row with `StaticCollisions`. Answers where it stopped and what it
    /// stuck in, and whether the flight has ended (a stop does not say so itself: the engine ends it there). A paused frame
    /// (`dt` 0) does nothing once launched: the engine does not update a held world's projectiles.
    pub fn update(
        &mut self,
        flight: &Flight,
        dt: f32,
        aim: Vec3,
        skip: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, bool) {
        // The unit direction to the aim, `Vector3::Normalized` (0x00451A30) as `GetLaunchRotation` (the call at 0x007E7F56) and
        // `UpdateFlying` (0x007E92EF) take it: (1, 0, 0) within a millimetre of it.
        let toward = |from: Vec3| (aim - from).normalized();
        if !self.launched {
            self.launched = true;
            // `Launch` (0x007E80E0) turns the model by the held model's own world turn ([`Self::held_in`], 0x007E81D9) or, with
            // none, by `GetLaunchRotation` (0x007E7F20, 0x007E8205), and, for a miss, by `ScatterMissAim`'s turn after it
            // (0x007E822A, [`scatter_miss_aim`], the heading it left): no arc is then flown. An arc out of reach of the usual
            // aim, which only `GetLaunchRotation` solves, marks it for removal either way (0x007E6850).
            let turn = if self.unreachable {
                None
            } else if self.heading != Vec3::ZERO {
                // The scatter's turn was set over the hold's (0x007E79BC after 0x007E81D9).
                self.held = None;
                self.rotation()
            } else if let Some(held) = self.held {
                Some(held)
            } else {
                self.launch_rotation(flight, aim)
            };
            let Some(turn) = turn else {
                self.unreachable = true;
                return (None, true);
            };
            // The model leaves along its turn's y axis (`Quaternion::GetYAxis` 0x004CBD30 of `GetModelRotation` 0x007E6D80),
            // whatever its speed.
            let forward = turn.y_axis();
            self.velocity = forward * flight.initial;
            self.heading = forward;
            return (None, false);
        }
        if dt <= 0.0 {
            return (None, false);
        }
        if flight.simulation {
            self.velocity += GRAVITY * flight.mass * dt;
        } else {
            let speed = flight.step(self.speed(), dt);
            self.velocity = toward(self.at) * speed;
        }
        // The step is v x dt added to the position (`ADDPS` 0x007E93A6) and its length taken back off it (`SUBPS`
        // 0x007E93AE); the step's end is the aim where the aim is nearer than that (`FCOMPP` 0x007E9438, `JNZ` 0x007E943F
        // keeping the step on a tie or a NaN).
        let stepped = self.at + self.velocity * dt;
        let to = if self.at.distance(aim) < stepped.distance(self.at) {
            aim
        } else {
            stepped
        };
        let sweep = flight
            .static_collisions
            .then_some(if flight.simulation { 0.0 } else { skip });
        let (stop, moved) = self.travel(to, sweep, flight.length, shooter, target, roll, ray);
        // The distance flown does not end it here: `CProjectile::Update` (0x007E9630) tests it before the next update.
        let arrived = moved < SHORTEST_STEP || (!flight.simulation && self.at.distance(aim) < ARRIVED_WITHIN);
        if stop.is_none() && !arrived {
            // The model's turn is the yaw and pitch of the velocity made unit (`Vector3::Normalized`, the call at 0x007E95CE,
            // then `Elevation`, `ToAngle` and `FromYawPitchRoll`, 0x007E95E0 to 0x007E95FA).
            self.heading = self.velocity.normalized();
            self.held = None;
        }
        (stop, arrived)
    }

    /// `CProjectile::GetLaunchRotation` (0x007E7F20) toward `aim`: `Quaternion::FromYawPitchRoll` of two angles in degrees,
    /// the yaw `ToAngle` of the normalized direction to the aim (`Vector3::Normalized` 0x00451A30, the call at 0x007E7F56: one
    /// straight above or below answers 0, along +y) and the pitch `ComputeLaunchAngle`'s for a solved arc, else the
    /// direction's `Elevation`. None where a ballistic arc cannot reach the aim.
    fn launch_rotation(&self, flight: &Flight, aim: Vec3) -> Option<Quat> {
        let d = aim - self.at;
        let n = d.normalized();
        let pitch = if flight.simulation {
            // The horizontal distance as `ComputeLaunchAngle` takes it: the squares summed wide and rounded to a float, then
            // its root (0x007E7D52 to 0x007E7D7B).
            let x = ((f64::from(d.x) * f64::from(d.x) + f64::from(d.y) * f64::from(d.y)) as f32).sqrt();
            launch_angle(flight.initial, flight.mass, x, d.z, self.wide_angle)?
        } else {
            n.elevation()
        };
        Some(Quat::from_yaw_pitch_roll(n.to_angle(), pitch, 0.0))
    }

    /// The rest of the path in one step, to `aim`, swept as an update's is (`sweep`: the skip, none for no sweep): the planned
    /// impact's finish of a shot, and a row not read. Answers as [`Flying::update`] does.
    pub fn finish(
        &mut self,
        aim: Vec3,
        sweep: Option<f32>,
        length: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, bool) {
        self.launched = true;
        let (stop, _) = self.travel(aim, sweep, length, shooter, target, roll, ray);
        (stop, true)
    }

    /// The position moved to `to`, the step's old to new position swept once the distance flown before it has reached the
    /// skip (0x007E8C10, the ray under [`ARROW_MASK`]); a stop that counts ([`arrow_stopped_by`]) leaves it at the hit point
    /// moved forward by [`stuck_depth`] of the model's `length` (0x007E9474). The distance flown gains the length from the old
    /// position to the new one, wherever it was set, a stuck one too (`SUBPS` 0x007E94C7 after `SetPosition` 0x007E94BA,
    /// added at 0x007E9512). Answers the stop and that length.
    fn travel(
        &mut self,
        to: Vec3,
        sweep: Option<f32>,
        length: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, f32) {
        let moved = self.at.distance(to);
        let swept = sweep
            .filter(|skip| self.flown >= *skip && moved > 0.0)
            .and_then(|_| ray(self.at, to, ARROW_MASK))
            .filter(|(_, struck)| arrow_stopped_by(*struck, shooter, target));
        if let Some((point, struck)) = swept {
            let forward = if self.heading == Vec3::ZERO {
                divided(to - self.at, moved)
            } else {
                self.heading
            };
            let depth = stuck_depth(length, roll());
            let stuck = point + forward * depth;
            let moved = stuck.distance(self.at);
            self.at = stuck;
            self.flown += moved;
            let (object, surface) = match struck {
                Struck::Wall { surface } => (None, surface),
                Struck::Object(id) => (Some(id), None),
            };
            return (
                Some(ArrowStop {
                    point,
                    stuck,
                    object,
                    surface,
                }),
                moved,
            );
        }
        self.at = to;
        self.flown += moved;
        (None, moved)
    }
}

/// The distance over which a miss's scatter grows to its full size (the double 10.0 at 0x00AE7D48, divided at 0x007E785D).
const MISS_SCATTER_SPAN: f32 = 10.0;
/// The least a miss's scatter is, in metres (compared with the double at 0x00AF7608 at 0x007E78DE, the float 0.2 at 0x00B23A44
/// put in its place at 0x007E78ED).
const MISS_SCATTER_LEAST: f32 = 0.2;
/// How far out a miss's destination is put (the double 1000.0 at 0x00AEBC00, multiplied at 0x007E794A): the flight's own longest.
const MISS_DISTANCE: f32 = LONGEST_FLIGHT;

/// Where a missed arrow flies (`CProjectile::ScatterMissAim` 0x007E76D0, called once at the release for a result of 3 alone;
/// DAOLib dev/COMBAT.md:177): `p` is the arrow's place, `a` the usual aim (the crust hook, else the feet), `angle_degrees` the
/// rand() % 180 and `unit` the rand() / 32767 the exe draws. With dn the unit direction p to a (`Vector3::Normalized` 0x00451A30,
/// (1, 0, 0) within a millimetre, the guard at 0x007E773A, again for the offset's start after 0x007E7774), the offset starts across it, level: normalize(-dn x Z), Z x dn, (1, 0,
/// 0) for a vertical dn; it is turned about -dn by -angle (`FromAxisAngle` 0x004CBC40 at 0x007E77F1, the degrees by the double at
/// 0x00AF14C0; `RotateVector` 0x004CB6D0, the standard rotation), the same as about dn by +angle; its length is `unit` x
/// min(|d| / 10, 1), at least 0.2 m (0x007E78E9). The destination is p + normalize(a + offset - p) x 1000 (0x007E7941): a fixed
/// point, never re-aimed.
pub fn miss_destination(p: Vec3, a: Vec3, angle_degrees: f32, unit: f32) -> Vec3 {
    p + miss_way(p, a, angle_degrees, unit) * MISS_DISTANCE
}

/// The unit way from `p` to a miss's destination ([`miss_destination`]), normalize(a + offset - p) (0x007E7941), which the
/// model is also turned along (0x007E798D to 0x007E79BC).
fn miss_way(p: Vec3, a: Vec3, angle_degrees: f32, unit: f32) -> Vec3 {
    let d = a - p;
    let dn = d.normalized();
    let back = -dn;
    let across = back.cross(Vec3::Z).normalized();
    // About -dn by -angle, the degrees negated before they are made radians (the `NEG` at 0x007E77D1, the `FMUL` at
    // 0x007E77DF), by the exe's own two calls (0x007E77F1, 0x007E780B).
    let turn = Quat::from_axis_angle(back, crate::math::angle::degrees_to_radians(-angle_degrees));
    let offset = turn.rotate(across);
    let length = d.length();
    let size = (unit * (length / MISS_SCATTER_SPAN).min(1.0)).max(MISS_SCATTER_LEAST);
    // The offset is added to the aim before the place is taken off (`ADDPS` 0x007E7934, `SUBPS` 0x007E7939).
    let aim = offset * size + a;
    (aim - p).normalized()
}

/// The degrees a miss's scatter is turned by are drawn below this (`MOV ECX, 0xb4` at 0x007E77C0, the `IDIV` at 0x007E77C5).
const MISS_SCATTER_TURN: u32 = 180;
/// The C runtime's greatest `rand()`, which the scatter's size is drawn over (the double 32767.0 at 0x00AF7078, the
/// `FDIV` at 0x007E78C4).
const RAND_MAX: f32 = 32767.0;

/// `CProjectile::ScatterMissAim` (0x007E76D0), run within `Launch` (0x007E822A) for an attack of result 3, on `arrow` not yet
/// launched, `a` the usual aim (`GetDestination` 0x007E76E4): its draws, the turn `rand() % 180` (the call at 0x007E77BA)
/// and then the size `rand() / 32767` (the call at 0x007E78B7), both the C runtime's `rand` (0x008E6A8E), into
/// [`miss_destination`], which it answers (+0x4E0, 0x007E7985). The model is turned along the way there,
/// `FromYawPitchRoll(ToAngle, Elevation, 0)` (`SetModelRotation` 0x007E79BC, after the launch's own turn), and the launch
/// takes its velocity from that turn ([`Flying::update`]). For an arrow not held ([`Flying::held_in`]), `GetLaunchRotation`
/// (0x007E7F20, 0x007E8205) has run first toward `a`: a ballistic `flight` whose arc cannot reach it marks the arrow for
/// removal (0x007E6850), and the draws are made all the same; a held one took its model's turn instead (0x007E81D9) and
/// solves no arc. The target the arrow ignores (+0x4C0) is cleared (0x007E79C1): the caller flies it at the destination with none.
pub fn scatter_miss_aim(
    random: &mut crate::random::Randoms,
    arrow: &mut Flying,
    flight: Option<&Flight>,
    a: Vec3,
) -> Vec3 {
    if arrow.held.is_none() && flight.is_some_and(|flight| arrow.launch_rotation(flight, a).is_none()) {
        arrow.unreachable = true;
    }
    let angle = (random.crt_rand() % MISS_SCATTER_TURN) as f32;
    let unit = random.crt_rand() as f32 / RAND_MAX;
    let way = miss_way(arrow.at, a, angle, unit);
    arrow.heading = way;
    arrow.at + way * MISS_DISTANCE
}

/// A stop applied to the swing the arrow carries (0x007E94AB): each hand's result becomes BLOCKED unless it is a miss (3); a
/// roll of 0 (no attack with that hand) stays 0. So only a would-be hit turns BLOCKED, and the scripts then turn it into a
/// miss with the floating "Blocked" (combat_h.nss:1062-1079). No facing or stance test exists.
/// Deliberate departure: the engine's wall hit writes no id, so the projectile's target becomes the float bits of the
/// step's length; here a wall strikes no object (`ArrowStop::object` none) and the target is kept.
pub fn block_arrow(swing: &mut Swing) {
    for h in swing
        .hands
        .iter_mut()
        .filter(|h| h.result != 0 && h.result != RESULT_MISS)
    {
        h.result = RESULT_BLOCKED;
    }
}

/// How many impact effects an attacker keeps for `GetAttackImpactDamageEffect`: `CCCombatData::StoreImpactEffect`
/// (0x007C3840, read 2026-11-06) drops the oldest once a push leaves more than 5.
const KEPT_EFFECTS: usize = 5;

/// One hand's record of an attack, as `SetAttackResult` leaves it: the result (`COMBAT_RESULT_*`,
/// 0 for no attack with the hand), the target (the attack command's object 0), and the id of its
/// damage effect (0 for a miss, which keeps none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    pub result: i32,
    /// The target's object id; `AttackRecord::GetTarget` (0x006A0480) is the object by this id (none for no record), here `World::get`.
    pub target: u32,
    pub effect: i32,
}

impl Hand {
    /// A hand's record as every command's end leaves it (`Commands::EndShared` 0x00746900, 0x00746A97-0x00746AB5): result 0,
    /// target and effect -1, so a later impact frame raises nothing (DAOLib dev/TURN_BASED.md, "A soft ClearAllCommands
    /// mid-swing").
    pub const RESET: Hand = Hand {
        result: 0,
        target: OBJECT_INVALID,
        effect: -1,
    };
}

impl Default for Hand {
    fn default() -> Self {
        Self {
            result: 0,
            target: OBJECT_INVALID,
            effect: 0,
        }
    }
}

/// An attacker's record of its swing (the exe's combat record, `0x006A0160` and `0x006A0170`
/// for the main and off hand), the times the scripts set, and the damage effects kept for the
/// impacts by id.
#[derive(Clone, Debug, Default)]
pub struct AttackRecord {
    pub hands: [Hand; 2],
    /// `SetAttackDuration`'s seconds, and `SetAimLoopDuration`'s.
    pub duration: Option<f32>,
    pub aim_loop: Option<f32>,
    pub effects: Vec<(i32, EffectData)>,
}

/// What `COMMAND_PENDING` decided: each hand's record and the swing's times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swing {
    pub hands: [Hand; 2],
    pub duration: Option<f32>,
    pub aim_loop: Option<f32>,
    /// The impact event's string has "|Left" in it ([`swing_is_main_hand`] false, `0x0069E690` testing the string at the
    /// event's +0x1C): its on-hit weapon is the off hand's item ([`crate::game::items::item_props::landed_blow`]).
    pub left: bool,
}

impl AttackRecord {
    /// The record a command's end leaves (`Commands::EndShared` 0x00746900): both hands reset and the combat data's two
    /// times (+0x60 the aim loop's, +0x64 the attack's: `SetAimLoopDuration`, `SetAttackDuration`, 0x00659D30) zeroed
    /// (0x00746A74-0x00746A85). The kept damage effects stay: the impacts take them by id.
    pub fn end_command(&mut self) {
        self.hands = [Hand::RESET; 2];
        self.duration = None;
        self.aim_loop = None;
    }
}

impl Swing {
    /// Whether every hand that attacks misses (the swing animation of a miss).
    pub fn missed(&self) -> bool {
        self.hands
            .iter()
            .filter(|h| h.result != 0)
            .all(|h| h.result == RESULT_MISS)
    }

    /// The swing as one animation event of its clip strikes it: only the hand that event is for keeps its record (an
    /// impact event raises the blow of its own hand, `0x006A6230`; a hand with no record, result 0, raises none). Which
    /// hand's weapon the blow's on-hit events take is the event's own test, [`swing_is_main_hand`], not this hand.
    pub fn of_hand(&self, hand: usize) -> Swing {
        let mut one = self.clone();
        for (i, h) in one.hands.iter_mut().enumerate() {
            if i != hand {
                *h = Hand::default();
            }
        }
        one
    }
}

/// The text `CCCreature::SwingIsMainHand` looks for in an impact event's string (the wide string at 0x00B0F2EC).
pub const LEFT_SWING: &str = "|Left";

/// `CCCreature::SwingIsMainHand` (0x0069E690): whether an animation event's string (its +0x1C) lacks [`LEFT_SWING`]
/// (`ECString::Find` 0x004C0FB0 from 0 answering -1, 0x0069E6E8), case and all. False makes the off hand's item the
/// blow's weapon for its on-hit events (`RaiseAttackImpact` 0x006A6080 at 0x006A61A1, slot 1 for false) and its sounds'.
pub fn swing_is_main_hand(event_text: &str) -> bool {
    !event_text.contains(LEFT_SWING)
}

/// Which hand an AttackImpact event (animation event 1) is for: the off hand's when its string names "Left" (the dual
/// wielders' left swings, `0x006A6230` picking the off-hand record by the string at `0x00B0F840`; DAOLib
/// dev/ANIMATION.md, "Dual wield"), else the main hand's. A creature that holds nothing in its off hand has no record
/// there, so its clips' "|Left" impacts raise nothing: the rage demon's attack_v1, v4 and v6 never strike (seen in
/// Eluvian, 13 of 25 swings with an impact).
pub fn impact_hand(event_text: &str) -> usize {
    usize::from(event_text.contains("Left"))
}

/// A creature's personal space, `CCCreature::PersonalSpace` (slot 39, 0x006A21A0): its appearance record's radius (+0x60 of
/// `[+0x7B0]`, 0x006A21A8 not taken: the record exists with the creature), as `CAppearance::SizeFromAprBase` (0x00748A40) and
/// `SetRadius` (0x007484A7 `FST [ESI + 0x60]`) stored it: apr_base's `PerSpace` as the cell holds it, a 0 kept, else
/// [`APPEARANCE_RADIUS`], with no tables too. The record null (0x006A21A8 taken, `FLDZ`) is a creature not yet given an
/// appearance, none in the script world.
pub fn per_space(f: &Functions<'_>, object: u32) -> f32 {
    let appearance = f.world.get(object).map_or(0, |o| o.appearance);
    per_space_of(f.data, appearance)
}

/// [`per_space`] of an appearance row, over the data tables alone.
pub fn per_space_of(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> f32 {
    data.and_then(|d| d.m2da_float(TABLE_APPEARANCE, "PerSpace", appearance, ""))
        .unwrap_or(APPEARANCE_RADIUS)
}

/// The distance between centres a melee attack strikes from: both personal spaces (a non-creature's 0.0) and 1.2 m.
pub fn reach(f: &Functions<'_>, attacker: u32, target: u32) -> f32 {
    ranged_spaces(f, attacker, target) + MELEE_REACH
}

/// The range a creature's attack shoots from, where it has a ranged weapon (`HasRangedWeapon` 0x006A2AD0: a humanoid
/// whose main hand holds a staff, a bow or a crossbow) and the approach is sub-action 15 (`0x007AA200`, DAOLib
/// dev/TURN_BASED.md, "An approach: its two kinds"), as `Commands::AttackStart` (0x00742FD0) reads it; none where it attacks
/// in melee (sub-action 4, the ring).
pub fn ranged_range(f: &Functions<'_>, attacker: u32) -> Option<f32> {
    f.ranged_attack_range(attacker)
}

/// `CCCreature::HasRangedWeapon` (0x006A2AD0), as the attack's end (0x00746B30) and the turn to the target (0x007A69E0) ask it.
pub fn has_ranged_weapon(f: &Functions<'_>, creature: u32) -> bool {
    f.has_ranged_weapon(creature)
}

/// `Commands::AttackEnd` (0x00746B30): the pause is played (row 1 through the creature's slot 44) only where the command's status
/// (the handler's +0x50, the status `SendCommandComplete` 0x00743DD0 sends as the event's int 1) is not 1, successful, and
/// the creature has a ranged weapon (`HasRangedWeapon` 0x006A2AD0, `ranged`); a melee attacker's, or a ranged one's after a
/// success, is played nothing.
pub fn attack_end(status: i32, ranged: bool) -> bool {
    status != crate::game::commands::SUCCESSFUL && ranged
}

/// Whether a ranged attacker stands within its range of the target: the distance on the ground (x and y) at most
/// the weapon's `range` and at least both personal spaces (the approach's arrival, `0x007AA200`: the spaces are a
/// least distance, not added to the range). A target that is not a creature has no space of its own: `PersonalSpaces`
/// `CCObject::PersonalSpaces` (`0x00695320`) is the plain sum of the two objects' slot 39, and `CCObject`'s slot 39 is `0x0083A430` (`fldz`: 0.0), which
/// items, triggers and placeables inherit; only `CCCreature::PersonalSpace` (`0x006A21A0`) reads apr_base (DAOLib dev/TURN_BASED.md,
/// "PersonalSpaces(a, b)"). Line of sight, which the exe also
/// asks (`0x0067C750`), is not asked here: the host's.
pub fn in_ranged_reach(f: &Functions<'_>, attacker: u32, target: u32, range: f32) -> bool {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    let spaces = ranged_spaces(f, attacker, target);
    let d = (a.position.x - t.position.x).hypot(a.position.y - t.position.y);
    (spaces..=range).contains(&d)
}

/// How long a ranged attack's projectile flies from the shooter to the target: prj_base's flight of the weapon's
/// projectile (`Flight`, ability.rs; the ammunition's row) over the distance on the ground; 0 where the weapon has no projectile row or no
/// tables are at hand. The engine's own shot is a projectile object (`0x007E87C0` makes the impact), so the blow lands
/// after the flight, not at the launch (side by side with the game, 2026-10-21: an arrow's impact about 0.1 s after
/// the launch event).
pub fn ranged_flight_seconds(f: &Functions<'_>, attacker: u32, target: u32) -> f32 {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return 0.0;
    };
    let d = (a.position.x - t.position.x).hypot(a.position.y - t.position.y);
    ranged_flight(f, attacker).map_or(0.0, |flight| flight.seconds_to(d))
}

/// The prj_base `Flight` of a ranged attacker's projectile: none without a projectile row or tables.
pub fn ranged_flight(f: &Functions<'_>, attacker: u32) -> Option<crate::game::combat::ability::Flight> {
    f.weapon_projectile(attacker).and_then(|row| {
        f.data
            .and_then(|data| crate::game::combat::ability::Flight::read(data, row))
    })
}

/// The prj_base row of the projectile a creature's ranged attack shoots: bitm_base's `Projectile` of the ammunition
/// item's base item (the engine fills the slot itself, items.rs `default_ammo`), the main hand's `PROJECTILE_OVERRIDE`
/// replacing it; none without ammunition. Its sounds are the row's: `SoundFlying` in flight, `SoundMatType` at the impact
/// (DAOLib dev/EFFECTS.md, "prj_base"; dev/COMBAT.md, "A shot's projectile").
pub fn ranged_projectile(f: &Functions<'_>, attacker: u32) -> Option<i32> {
    f.weapon_projectile(attacker)
}

/// The effect row attached to a ranged attack's projectile: the ammunition item's `ITEM_CRUST` local, 0 for none.
pub fn ranged_projectile_crust(f: &Functions<'_>, attacker: u32) -> i32 {
    f.weapon_projectile_crust(attacker)
}

/// The prj_base row an ability launches: the weapon's (as an attack's) where its `Flags` bit 0 is set, else its own.
pub fn ability_projectile(f: &Functions<'_>, caster: u32, ability: &crate::game::combat::ability::AbilityRow) -> i32 {
    f.ability_projectile(caster, ability)
}

/// `CCObject::PersonalSpaces` (0x00695320): the sum of both objects' slot 39 ([`space_of_target`]), the least distance of a
/// ranged approach. Each side is asked alike (0x00695336, 0x00695351): one gone (the pointer null, 0x0069532C, 0x00695347)
/// or no creature adds 0.0. The exe adds the first's space to a 0.0 constant (0x00695338, the double at 0x00ADE210), which
/// only turns a -0.0 space into +0.0: not written here, as the callers only compare the sum with a distance or add to it.
pub fn ranged_spaces(f: &Functions<'_>, attacker: u32, target: u32) -> f32 {
    space_of_target(f, attacker) + space_of_target(f, target)
}

/// An object's slot 39 as `CCObject::PersonalSpaces` (`0x00695320`) sums it: a creature's `PerSpace`, 0.0 for any other object
/// (`CCObject` slot 39 = `0x0083A430`, `fldz`, which items, triggers and placeables inherit; DAOLib dev/TURN_BASED.md).
pub(crate) fn space_of_target(f: &Functions<'_>, object: u32) -> f32 {
    match f.world.get(object) {
        Some(o) if o.kind == crate::world::ObjectType::Creature => per_space(f, object),
        _ => 0.0,
    }
}

/// What a ranged approach does on an update that finds the walker within its stop distance `stop` but without a
/// line of sight where one is needed (the move update `0x007A9130`, DAOLib dev/TURN_BASED.md "An approach"; Attack.cpp
/// `RangedWalk`): the stop distance is cut by 1 m and the walk goes on (`Some(1.0)`), until a cut would bring it to
/// both personal spaces `spaces`, when the walk is given up as though arrived and no shot follows (`None`).
pub fn sight_cut(stop: f32, spaces: f32) -> Option<f32> {
    (stop - 1.0 > spaces).then_some(1.0)
}

/// One run of a ranged attack's approach as the exe runs it (sub-action 15, 0x007AA200 and the move update 0x007A9130; DAOLib
/// dev/TURN_BASED.md:194, the band and pacing): `within` is `WithinBand` (0x007A3090) of the target's place stored at the first run with the
/// persistent `float2` (written at the first run as range - least, then only by the cut, never by a re-path); `sight` the attack's
/// own ray (asked only when within). Seen: the walk ends as an arrival. Not seen: `float2` -= 1 and the walk goes on, unless the new
/// value would be at most both personal spaces `spaces`, when the walk ends as an arrival with no shot following (the status -6
/// made 1). Answers (arrived, the new float 2, whether it was given up for want of a sight).
pub fn ranged_run(within: bool, sight: bool, float2: f32, spaces: f32) -> (bool, f32, bool) {
    match (within, sight) {
        (true, true) => (true, float2, false),
        (true, false) if float2 - 1.0 > spaces => (false, float2 - 1.0, false),
        (true, false) => (false, float2, true),
        (false, _) => (false, float2, false),
    }
}

/// How much farther than melee reach a blow or a use strikes (the double at `0x00ADE218`).
pub const STRIKING_EXTRA: f32 = 1.0;

/// `CCCreature::InStrikingReach` (`0x006A3DC0`, ID 14500; DAOLib `Addresses.h`), the swing's and the use's test: true unless the
/// target is a creature (its type byte is 6); else the distance in x and y from the attacker's position to the target's
/// slot 29 point is at most both personal spaces + 1.2 + 1.0. Slot 29 of `CCCreature` (`CCCreature::GetStrikePoint`, `0x006A4EA0`) is the creature's
/// position overridden by the centre of the nearest usable melee ring (`MeleeRings::NearestUsableRing`, `0x007CC1A0`; [`crate::game::combat::melee_ring::striking_point`]),
/// which for an offset 0 (the humans) is the position and for a wolf is 0.6 of its `MeleeRingOffset` 0.4 along its facing
/// (`CreateMeleeRings` 0x006AC39E; DAOLib dev/TURN_BASED.md,
/// "Slot 29 (vtable +0x74) is not the position for a creature"). That is 1 m more lenient than `InMeleeReach`'s
/// centres, which the approach arrives by.
///
/// The distance is worked as the exe works it (0x006A3E0E-0x006A3E39): x and y differences as floats, their squares summed
/// and rounded to a float, its square root rounded again ([`crate::game::combat::perception::distance_2d`]). The reach is the
/// spaces plus 1.2 rounded to a float (0x006A3DF2), plus 1.0 rounded again (0x006A3E4B): float sums, as both doubles are
/// floats widened. The test is out of reach only where the reach is below the distance (`TEST AH, 0x5; JP` at
/// 0x006A3E57): a distance that is not a number (unordered) is in reach.
pub fn in_striking_reach(f: &Functions<'_>, attacker: u32, target: u32) -> bool {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    if t.kind != crate::world::ObjectType::Creature {
        return true;
    }
    let point = crate::game::combat::melee_ring::striking_point(f, target, a.position);
    let d = crate::game::combat::perception::distance_2d(a.position, point);
    let within = reach(f, attacker, target) + STRIKING_EXTRA;
    within.partial_cmp(&d) != Some(std::cmp::Ordering::Less)
}

/// The bit of `GetEffectsFlags` (`0x00A64740`) that the swing's first run tests on the attacker (`& 4`, 0x007A8832):
/// script.ldf's `EFFECT_FLAG_DISABLE_COMBAT` (4).
pub const FLAG_SWING_DISABLED: i32 = 4;

/// The bit of `GetEffectsFlags` that fails a turn (`CSSubActionHandler::TurnToward` 0x007A51F0, `& 2`): movement disabled.
pub(crate) const FLAG_TURN_DISABLED: i32 = 2;

/// The turn's failure, -8 (the same code as the swing's, `ability::DISABLED`).
pub const TURN_DISABLED: i32 = crate::game::combat::ability::DISABLED;

/// Whether the creature's effects forbid its turn to face (`TurnToward`, asked only when the angle is over a degree).
pub fn turn_disabled(f: &mut Functions<'_>, object: u32) -> bool {
    crate::game::effects::effects_flags(f.world, f.data, object) & FLAG_TURN_DISABLED != 0
}

/// The angle within which `CSSubActionHandler::TurnToward` (0x007A51F0) is done, degrees: the float 1.0 at 0x00B596AC, read at
/// 0x007A52C6, 0x007A52F5 and 0x007A53F8 (not `SetDesiredFacing`'s own start test, the cosine at 0x00B596E0).
pub const TURN_TOWARD_DONE: f32 = 1.0;

/// The squared length of the way to the turn's goal under which `CSSubActionHandler::TurnToward` (0x007A51F0) is done at
/// once: the float 1e-6 at 0x00B21168 (the compare at 0x007A521F, of the way's three components).
pub const TURN_NO_WAY_SQUARED: f32 = 1e-6;

/// What one run of `TurnToward` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRun {
    /// 1: facing the way (within [`TURN_TOWARD_DONE`]), or a way of no length.
    Done,
    /// 0: still turning; the movement controller is given the way again (`SetDesiredFacing`, and for a turn to an object
    /// `SetMoveTarget`, so each update turns toward the object where it now is).
    Turning,
    /// -8: over the angle with the effects' bit 2 set.
    Disabled,
}

/// One run of `CSSubActionHandler::TurnToward` (0x007A51F0), every caller's (the turn to an object 39, to a point 40, to a
/// facing 42): a `way` whose squared length is under 1e-6 is done at once (0x007A522A, the float at 0x00B21168); else the angle
/// is |Wrap(ToAngle(normalize(way.x, way.y, 0)) - `facing`, -180, 180)| (0x004EE570, 0x004EDD70), `facing` the object's in the
/// game's degrees. Within [`TURN_TOWARD_DONE`] it is done, on the first run (0x007A52D3) as on a later one (0x007A53F8, where
/// the controller's move target is cleared and its turn stopped); over it, a creature whose effects' flags have bit 2 fails
/// (0x007A52F5 not taken, 0x007A5301: `TURN_DISABLED`) on every run, else it turns on, as does an angle that is not a number
/// (the jump at 0x007A52F5 taken on unordered, the effects not asked). The run's turn step itself (0x007A534E,
/// a creature not drawn) is the host's.
pub fn turn_toward_run(f: &mut Functions<'_>, object: u32, way: Vec3, facing: f32) -> TurnRun {
    // 0x007A521F `FCOMP float [0x00b21168]`: the squared length below it.
    if way.length_squared() < TURN_NO_WAY_SQUARED {
        return TurnRun::Done;
    }
    let desired = Vec3::new(way.x, way.y, 0.0).normalized().to_angle();
    // `TurnToward` 0x007A51F0: `Angle::Wrap` (0x004EDD70) of the difference to -180 and 180, made absolute.
    let angle = crate::math::angle::wrap_degrees(
        desired - facing,
        -crate::math::angle::HALF_TURN,
        crate::math::angle::HALF_TURN,
    )
    .abs();
    if angle <= TURN_TOWARD_DONE {
        return TurnRun::Done;
    }
    // 0x007A52F5 (`TEST AH, 0x5; JP 0x007a5311`): the effects are asked only for an angle over the degree. An angle that is
    // not a number (unordered) is neither within it nor over it: it skips the effects and turns on (0x007A53F8 to 0x007A543F).
    if angle > TURN_TOWARD_DONE && turn_disabled(f, object) {
        return TurnRun::Disabled;
    }
    TurnRun::Turning
}

/// The point `CSSubActionHandler::TurnToObject` (sub-action 39, 0x007A69E0) turns the owner toward: the target's position when the
/// owner holds a ranged weapon, else the target's strike point as seen from the owner (`GetStrikePoint`, slot 29, 0x006A4EA0;
/// [`crate::game::combat::melee_ring::striking_point`]). None where the owner is not a live creature or the target is gone (the
/// answer -1). The ranged test is the owner's `HasRangedWeapon` (0x007A6A76 `JNZ` on its answer). `TurnToPoint` (40, 0x007A6AF0) turns
/// toward its data's point.
pub fn turn_goal(f: &Functions<'_>, owner: u32, target: u32) -> Option<Vec3> {
    let o = f.world.get(owner)?;
    if o.kind != crate::world::ObjectType::Creature || f.world.is_dead(owner) {
        return None;
    }
    let here = o.position;
    let t = f.world.get(target)?;
    if f.ranged_attack_range(owner).is_some() {
        Some(t.position)
    } else {
        Some(crate::game::combat::melee_ring::striking_point(f, target, here))
    }
}

/// The way `CSSubActionHandler::TurnToObject` (0x007A69E0) hands `TurnToward` (0x007A51F0, the call at 0x007A6AD2): from the
/// owner at `here` to its [`turn_goal`] (`SUBPS` at 0x007A6AAC), made unit by `Vector3::Normalized` (0x00451A30, the call at
/// 0x007A6AB5). So the way always has a length: a goal within 0.001 m of the owner is the way +x (`Normalized`'s answer for a
/// vector of no length), which is turned toward, not done at once as `TurnToward`'s own test (0x007A521F) would leave it.
pub fn turn_to_object_way(goal: Vec3, here: Vec3) -> Vec3 {
    (goal - here).normalized()
}

/// The way `CSSubActionHandler::TurnToPoint` (sub-action 40, 0x007A6AF0) hands `TurnToward` (0x007A51F0, the call at
/// 0x007A6B79): from the owner at `here` (its +0x120) to the sub-action's vector 0 `point` (`CDataArrays::GetVector`
/// 0x00A59F10; `SUBPS` at 0x007A6B5B), made unit by `Vector3::Normalized` (0x00451A30, the call at 0x007A6B64), as
/// [`turn_to_object_way`] makes its own. A point within 0.001 m of the owner is so the way +x, turned toward, not done at
/// once by `TurnToward`'s test of a way of no length.
pub fn turn_to_point_way(point: Vec3, here: Vec3) -> Vec3 {
    (point - here).normalized()
}

/// The clips of `AttackPendingTurn`'s turn: 179 for a target on the right, 180 on the left.
pub const PENDING_TURN_RIGHT: i32 = 0xB3;
pub const PENDING_TURN_LEFT: i32 = 0xB4;
/// Its float 1 (the float 0.25 at 0x00AFF3E8, loaded at 0x007A36B7 for `SetFloat(1, ..)`): the share of the clip the placement's yaw eases
/// over (`PlayAnimation` 0x007A4390 passes float 1 to `ApplyAnimationPlacement` 0x007A3370), not a blend.
pub const PENDING_TURN_BLEND: f32 = 0.25;

/// The turn `CSSubActionHandler::AttackPendingTurn` (sub-action 13, added by `AttackPrepare` 0x007A6150) asks for: a sub-action 37
/// playing `clip` with flag 2, the angle `facing` (the turned-to direction, `Vector::ToAngle`) and the placement's share
/// [`PENDING_TURN_BLEND`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingTurn {
    pub clip: i32,
    pub facing: f32,
}

/// `CSSubActionHandler::AttackPendingTurn` (0x007A3440): -3 for an owner that is not a creature; -8 where its effects' flags say it
/// cannot swing (bit 4) or turn (bit 2); -7 for a target that is gone. Then `COMMAND_PENDING` (35) runs on the owner's script
/// (ints 1 and 1, objects the owner and the target, as [`attack_pending`]'s) and the owner's command result (+0x3D4, what
/// `SetCommandResult` last left, not reset here) must be 1, else -1. Then the turn: the direction to the target's strike point,
/// its side against the owner's right (facing x up) picking the clip (right 179, left 180), and the facing the perpendicular to
/// it that `ToAngle` reads (`atan2(-x, y)`).
///
/// The turn reads the owner's place (+0x120) and orientation vector (+0x130) after the script has run (0x007A35BB, 0x007A35D1).
/// The direction (strike point - place) is `Vector3::Normalized`'s, (1, 0, 0) when it is too short (0x007A35FC); the right is
/// `Cross(+0x130, UnitZ)` of the raw vector (0x007A35DD), so an upright vector has no right. A `Dot3` of the two over 0
/// (0x007A3614 `FLDZ; FCOMP`, `TEST AH, 0x5; JP`) picks 179 and `Cross(UnitZ, d)`; zero, less or NaN picks 180 and
/// `Cross(d, UnitZ)` (0x007A363B).
pub fn attack_pending_turn(f: &mut Functions<'_>, owner: u32, target: u32) -> Result<PendingTurn, i32> {
    use crate::world::ObjectType;
    if f.world.get(owner).is_none_or(|o| o.kind != ObjectType::Creature) {
        return Err(-3);
    }
    let flags = crate::game::effects::effects_flags(f.world, f.data, owner);
    if flags & (FLAG_SWING_DISABLED | FLAG_TURN_DISABLED) != 0 {
        return Err(crate::game::combat::ability::DISABLED);
    }
    if f.world.get(target).is_none() {
        return Err(TARGET_DESTROYED);
    }
    let mut e = EventData::new(COMMAND_PENDING);
    e.creator = owner;
    e.target = owner;
    e.ints = vec![crate::game::commands::ATTACK, 1];
    e.objects = vec![owner, target];
    if let Err(error) = f.run_on_object(owner, e) {
        f.log.push(format!("COMMAND_PENDING of {owner}: {error}"));
    }
    let Some((here, orientation)) = f
        .world
        .get(owner)
        .filter(|o| o.command_result == 1)
        .map(|o| (o.position, o.orientation))
    else {
        return Err(FAILED);
    };
    let aim = crate::game::combat::melee_ring::striking_point(f, target, here);
    let d = (aim - here).normalized();
    let right = orientation.cross(Vec3::Z);
    let (clip, out) = if d.dot(right) > 0.0 {
        (PENDING_TURN_RIGHT, Vec3::Z.cross(d))
    } else {
        (PENDING_TURN_LEFT, d.cross(Vec3::Z))
    };
    Ok(PendingTurn {
        clip,
        facing: out.to_angle(),
    })
}

/// The most elevation, in degrees, between attacker and target a swing strikes across (the double 60.0 at `0x00B03BF8`,
/// the angle `Vector::Elevation` `0x004EE5A0`, 0x007A88FE).
const MOST_ELEVATION: f32 = 60.0;

/// The swing's resolution, as `CSSubActionHandler::Swing` (`0x007A87C0`) asks for it (DAOLib dev/COMBAT.md, "The swing"):
/// the first run's failures, none of which waits, in the exe's order: −1 for an attacker that is dead (slot 0x1D0,
/// 0x007A8820), −8 for the attacker's flags (`0x00A64740` & 4, 0x007A8832), −7 for the target gone or dead (0x007A8BF8), −1
/// out of striking reach (`InStrikingReach`, 0x007A88A9, to 0x007A8965 `or eax, -1`), more than 60 degrees of elevation
/// (0x007A88FE) or out of line of sight (`Combat::LineOfSight` 0x0067C750, 0x007A8913); else `COMMAND_PENDING` run at once on the attacker's script and the
/// results it left read back (`GetSwingResults` 0x006A40D0): with both hands' results 0, or either a deathblow (4), it fails
/// (−1; a deathblow's −2 is the clear `CommandDeathBlow` put in front makes inside COMMAND_PENDING, not the swing's answer).
///
/// `CommandAttack`'s forced result (its int 2, `nForcedResult`, kept here as the command's int 0; [`forced_result`]) not 0
/// skips COMMAND_PENDING (0x007A8980): the swing plays that result over every hand ([`swing_key`]) and the records are left as
/// they are, so its impacts raise nothing.
///
/// A ranged attacker's shot is not the swing: its step (`CSSubActionHandler::ShotPending`, sub-action 2, `0x007A6490`, read
/// 2026-11-06) answers −3 for an attacker gone or dead, −8 for its flags' bit 4, −7 for a target gone or dead; then with a forced
/// result writes it as the main hand's result, else runs COMMAND_PENDING and asks only that the command's result (+0x3D4,
/// `SetCommandResult`) is 1, else −1: the hands' results are not tested.
pub fn attack_pending(f: &mut Functions<'_>, attacker: u32, target: u32, ranged: bool) -> Result<Swing, i32> {
    // ShotPending: 0x007A64ED and 0x007A6502 `JZ 0x007a6677` (`MOV EAX, 0xfffffffd`, -3) for an attacker gone or dead, its
    // 0x007A6510 `TEST AL, 0x4` as the swing's.
    if let Some(failure) = swing_run_failure(f, attacker) {
        return Err(if ranged && failure == FAILED {
            NO_SHOOTER
        } else {
            failure
        });
    }
    // Swing 0x007A888A / 0x007A8899 `JZ|JNZ 0x007a8bf8` (-7); ShotPending 0x007A6530 / 0x007A6540 `JZ 0x007a665d` (-7). Both
    // ask `ForScript_IsDead` (0x00695300, 0x007A8892 and 0x007A6538) of whatever object the target is: health at or below 0,
    // so a placeable with none left is gone as a dead creature is.
    if f.world.get(target).is_none() || f.world.is_dead(target) {
        return Err(TARGET_DESTROYED);
    }
    if !ranged && !swing_may_strike(f, attacker, target) {
        return Err(FAILED);
    }
    // Swing 0x007A8935 `PUSH 0x2; CALL GetInteger` and 0x007A893E `JNZ 0x007a8980` (forced: 0x007A8984 the mask 3); ShotPending
    // 0x007A6554 `JNZ 0x007a663a` (0x007A6641 `MOV [main record], EDI`).
    let forced = forced_result(f.world, attacker);
    let swing_now = |world: &World| {
        world.get(attacker).map(|o| Swing {
            hands: o.creature.attack.hands,
            duration: o.creature.attack.duration,
            aim_loop: o.creature.attack.aim_loop,
            left: false,
        })
    };
    if forced != 0 {
        // The records untouched (0x007A8980); a shot writes the main hand's (0x007A6585).
        if ranged && let Some(o) = f.world.get_mut(attacker) {
            o.creature.attack.hands[0].result = forced;
        }
        return swing_now(f.world).ok_or(FAILED);
    }
    // The records are not reset here: every command's end did (`EndShared`, [`AttackRecord::end_command`]), and the scripts
    // write each hand they attack with.
    // `CCCreature::SignalAttackPending` (0x006A4000, from `Swing` 0x007A8949; the same event inline in `ShotPending`): the event,
    // its ints 1 and 1 and its objects the attacker and the target.
    let mut e = EventData::new(COMMAND_PENDING);
    e.creator = attacker;
    e.target = attacker;
    e.ints = vec![crate::game::commands::ATTACK, 1];
    e.objects = vec![attacker, target];
    if let Err(error) = f.run_on_object(attacker, e) {
        f.log.push(format!("COMMAND_PENDING of {attacker}: {error}"));
    }
    let swing = swing_now(f.world).ok_or(FAILED)?;
    if ranged {
        // ShotPending 0x007A65F0 `CMP dword ptr [ESI + 0x3d4], 0x1`, 0x007A65FC `JZ 0x007a6645` (`OR EAX, 0xffffffff`).
        if f.world.get(attacker).map(|o| o.command_result) != Some(1) {
            return Err(FAILED);
        }
        return Ok(swing);
    }
    // Swing 0x007A8961 `TEST AL, AL; JNZ 0x007a898c`, else 0x007A8965 `OR EAX, 0xffffffff`.
    if swing_results(swing.hands[0].result, swing.hands[1].result, 0).is_none() {
        return Err(FAILED);
    }
    Ok(swing)
}

/// The tests `CSSubActionHandler::Swing` (0x007A87C0) makes on every run, its first and each of its waits alike, before its
/// flag 0 (0x007A8867) sends a later run to the wait: −1 for an attacker that is no creature (0x007A880B) or is dead (slot
/// 0x1D0, 0x007A8820), −8 where its effects' flags have bit 4 (`GetEffectsFlags` 0x00A64740, 0x007A8830). So a swing whose
/// attacker dies or is disabled mid-clip ends at once, its blows not yet struck never landing.
pub fn swing_run_failure(f: &Functions<'_>, attacker: u32) -> Option<i32> {
    // 0x007A8809 `TEST EDI, EDI` / 0x007A8820 `CMP EAX, 0x1 (IsDead); JZ 0x007a8965` (`OR EAX, 0xffffffff`).
    if f.world
        .get(attacker)
        .is_none_or(|o| o.kind != crate::world::ObjectType::Creature)
        || f.world.creature_dead(attacker)
    {
        return Some(FAILED);
    }
    // 0x007A882E `TEST AL, 0x4` on `GetEffectsFlags`, 0x007A8830 `JZ`, else `MOV EAX, 0xfffffff8`.
    (crate::game::effects::effects_flags(f.world, f.data, attacker) & FLAG_SWING_DISABLED != 0)
        .then_some(crate::game::combat::ability::DISABLED)
}

/// `PlayAnimation`'s answer for a row with no animation name (−3): `CSSubActionHandler::PlayAnimation` 0x007A4390,
/// `return 0xfffffffd` after `GdaTables::HasAnimName`.
pub const PLAY_REFUSED: i32 = -3;

/// `ShotPending`'s answer for an attacker gone or dead (−3): `CSSubActionHandler::ShotPending` 0x007A6490, at 0x007A6677
/// `MOV EAX, 0xfffffffd`.
pub const NO_SHOOTER: i32 = -3;

/// `CommandAttack`'s `nForcedResult` (0x0066E710, its int 2; Paragon keeps it as the command's int 0) of the attack command the
/// creature has under way, 0 for none.
pub fn forced_result(world: &World, attacker: u32) -> i32 {
    world
        .get(attacker)
        .and_then(|o| o.current.as_ref())
        .filter(|c| c.kind == crate::game::commands::ATTACK)
        .and_then(|c| c.ints.first().copied())
        .unwrap_or(0)
}

/// `Combat::MergeAttackResults` (0x0069F530, read 2026-11-06): the one result a swing's two hands are animated by. A 2 (a
/// critical) counts as 1; a hand with 0 gives the other's (so a lone backstab, 9, stays 9); a hit with a hit or a miss is a hit,
/// two misses a miss; a deathblow (4) with any other hand a hit; anything else 0, which plays nothing.
/// The branches (disassembly): 0x0069F536/0x0069F542 the folds of 2; 0x0069F555 `TEST EDX, EDX; JNZ` (b 0: 0x0069F559 `MOV EAX,
/// ECX`, a); 0x0069F54C (a 0: b); 0x0069F55E a 1: 0x0069F563/0x0069F567 b 1 or 3 to 0x0069F587 (1), else 0x0069F56C (EAX 0);
/// 0x0069F56F a 3: 0x0069F574 b 1 to 1, 0x0069F579 b 3 to 0x0069F57D (3), else 0; 0x0069F582 a 4 to 1; anything else 0.
pub fn merge_attack_results(a: i32, b: i32) -> i32 {
    // `Combat::MergeAttackResults` 0x0069F530: 0x0069F536 `CMP ECX, 0x2`, 0x0069F53B the 1.
    let fold = |r: i32| if r == 2 { 1 } else { r };
    let (a, b) = (fold(a), fold(b));
    match (a, b) {
        (a, 0) => a,
        (0, b) => b,
        // 0x0069F530: 0x0069F567 `CMP EDX, 0x3`, 0x0069F56F `CMP ECX, 0x3`, 0x0069F582 `CMP ECX, 0x4`, 0x0069F587 the 1.
        (1, 1 | 3) | (3, 1) | (4, _) => 1,
        // 0x0069F530: 0x0069F579 `CMP EDX, ECX` with ECX 3, 0x0069F57D `MOV EAX, ECX`.
        (3, 3) => 3,
        _ => 0,
    }
}

/// `CCCreature::GetSwingResults` (0x006A40D0, its disassembly read 2026-11-06): none (the swing fails) where both hands' results
/// are 0 or either is a deathblow (4); else the merged result ([`merge_attack_results`]) and the hands the animation must fit:
/// 3 (either), or for a creature of weapon style 2 (dual weapons, `GetWeaponStyle` 0x006A3C30 now) bit 0 for a main hand of 1, 3
/// or 9 and bit 1 for an off hand so (a 2 counted as 1).
/// The branches: 0x006A40F1-0x006A40F7 both 0 to 0x006A418A (`XOR AL, AL`); 0x006A40FD/0x006A4106 `CMP ESI|EDI, 0x4; JZ
/// 0x006a418a`; 0x006A410B/0x006A4115 the folds of 2; 0x006A4125 the mask 3, and 0x006A4130 `CMP EAX, 0x2` (the weapon style)
/// for the per-hand bits of 9, 3, 1 (0x006A4135-0x006A4171); 0x006A4177 `CALL MergeAttackResults`.
pub fn swing_results(main: i32, off: i32, weapon_style: i32) -> Option<(i32, u8)> {
    if (main == 0 && off == 0) || main == RESULT_DEATHBLOW || off == RESULT_DEATHBLOW {
        return None;
    }
    // `CCCreature::GetSwingResults` 0x006A40D0: the folds of 2 (0x006A410B) and the hand bits of 9, 3 and 1 (0x006A4137-0x006A416C).
    let landed = |r: i32| matches!(r, 1 | 2 | 3 | 9);
    let mask = crate::game::performing::swing_hand_mask(weapon_style, [landed(main), landed(off)]);
    Some((merge_attack_results(main, off), mask))
}

/// The key the swing's animation is picked by (`CSSubActionHandler::Swing` 0x007A87C0, 0x007A8980-0x007A89EA): the forced result
/// over every hand (mask 3) where the command forces one, else [`swing_results`] of its hands. A result of 0 plays no clip and
/// the swing is over at once, with no impact.
pub fn swing_key(swing: &Swing, forced: i32, weapon_style: i32) -> (i32, u8) {
    if forced != 0 {
        // `CSSubActionHandler::Swing` 0x007A87C0: 0x007A8984 `MOV dword ptr [ESP + 0x2c], 0x3`.
        return (forced, 3);
    }
    // `CCCreature::GetSwingResults` 0x006A40D0: its failure plays nothing; the mask's 3 at 0x006A4125 `MOV dword ptr [EDX], 0x3`.
    swing_results(swing.hands[0].result, swing.hands[1].result, weapon_style).unwrap_or((0, 3))
}

/// How near the attacker must be to its ring place for the swing to start no lunge (the float 0.25 at 0x00AFF3E8).
pub const LUNGE_LEAST: f32 = 0.25;
/// The widest angle, in degrees, between the attacker's facing and the way from its place to the strike point (0x00AF7068).
pub const LUNGE_CONE: f32 = 30.0;
/// The lunge's time, ms (`StartRootMotionLunge` 0x006A3C50: the root motion's +0x64 = 0x1F4).
pub const LUNGE_MS: i32 = 500;

/// The swing's lunge (`CSSubActionHandler::Swing` 0x007A87C0 after its clip is played, 0x007A8A8E-0x007A8BA7, read 2026-11-06):
/// only at a creature target, and not where that target is itself lunging at this attacker (its attack target the attacker and
/// its root motion's +0x6A set, `IsRootMotionLunging` 0x006A3CB0). The attacker's place on the target's ring is asked and claimed
/// (`MeleeRingSpot`, slot 0x98, with the space 0.0: `fits` is the host's half of the place's test at that space, as
/// [`crate::game::combat::melee_ring::melee_ring_spot`] takes it); none fails the swing −5, its clip
/// already playing. Farther than 0.25 m from it, and with the way from it to the target's strike point (slot 0x74 from the
/// attacker's place) within 30 degrees of the attacker's facing, the lunge starts toward the place
/// (`CCCreature::StartRootMotionLunge` 0x006A3C50, ECX the attacker): unless the attacker's effects' flags have bit 1
/// (DISABLE_MOVEMENT), its root motion's target is the place, its ease-position byte +0x68 and run-without-a-clip byte +0x6A set
/// and its end 500 ms ([`LUNGE_MS`]); the creature's `lunging` flag is that +0x6A, which `EndShared` clears. The place stands at
/// on the ground under it (`melee_ring_place`: `PointFits` sets its z to the cell's height). The distance to it is three-dimensional (`Vector3::Magnitude` at
/// 0x007A8B1F). Answers the place lunged to.
pub fn swing_lunge(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    fits: &dyn Fn(Vec2) -> Option<f32>,
) -> Result<Option<Vec3>, i32> {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return Ok(None);
    };
    // 0x007A8AA5 `TEST EBX, EBX; JZ 0x007a8bac` (no creature target: no lunge); 0x007A8AAD-0x007A8AD2: the target's combat data
    // (+0xC60) with +4 the attacker (`CMP EAX, [ECX + 0x4]; JNZ`) and `IsRootMotionLunging` true (`JNZ 0x007a8bac`) skips it.
    if t.kind != crate::world::ObjectType::Creature
        || (t.creature.attack_target == Some(attacker) && t.creature.lunging)
    {
        return Ok(None);
    }
    let (here, orientation) = (a.position, a.orientation);
    // 0x007A8AF8-0x007A8B08 slot 0x98 (`MeleeRingSpot`) with `PUSH 0x0; PUSH 0x1; PUSH 0.0`; 0x007A8B0C `JZ 0x007a8bdb`
    // (`MOV EAX, 0xfffffffb`, -5).
    let Some(spot) = crate::game::combat::melee_ring::melee_ring_place(f, attacker, target, true, fits) else {
        return Err(crate::game::swing::NO_SPACE);
    };
    let off = here - spot;
    // 0x007A8B31 `Vector3::Magnitude`, 0x007A8B36 `FCOMP float [0x00aff3e8]`, 0x007A8B41 `TEST AH, 0x41; JNZ 0x007a8bac`: no
    // lunge at 0.25 m or nearer.
    if off.length() <= LUNGE_LEAST {
        return Ok(None);
    }
    let strike = crate::game::combat::melee_ring::striking_point(f, target, here);
    let way = strike - spot;
    // 0x007A8B75 `Vector3::Normalized` of the way (its (1, 0, 0) where there is none), 0x007A8B89 `Vector3::AngleBetween` of
    // the orientation (+0x130) and it: the angle on the ground, in degrees. 0x007A8B8E `FCOMP double [0x00af7068]`,
    // 0x007A8B99 `TEST AH, 0x5; JP 0x007a8bac`: the lunge only below 30 degrees.
    if orientation.angle_between(way.normalized()) >= LUNGE_CONE {
        return Ok(None);
    }
    // StartRootMotionLunge 0x006A3C5F `CALL GetEffectsFlags`, 0x006A3C64 `TEST AL, 0x1; JNZ 0x006a3ca8` (nothing set); else
    // 0x006A3C86 `MOV byte [EAX + 0xea], 0x1`, 0x006A3C90 the target at +0xD0, 0x006A3C97 +0xE8 = 1, 0x006A3C9E +0xE4 = 0x1f4.
    if crate::game::effects::effects_flags(f.world, f.data, attacker) & FLAG_MOVEMENT_DISABLED != 0 {
        return Ok(None);
    }
    if let Some(o) = f.world.get_mut(attacker) {
        o.creature.lunging = true;
    }
    Ok(Some(spot))
}

/// The bit of `GetEffectsFlags` that stops a creature's own movement (`EFFECT_FLAG_DISABLE_MOVEMENT`, 1): an approach's later
/// runs fail −8 with it (`ApproachMelee` 0x007AA560 at 0x007AA7D0), and the swing's lunge does not start (0x006A3C64).
pub const FLAG_MOVEMENT_DISABLED: i32 = 1;

/// Whether the creature's effects forbid its own movement ([`FLAG_MOVEMENT_DISABLED`]).
pub fn movement_disabled(f: &Functions<'_>, object: u32) -> bool {
    crate::game::effects::effects_flags(f.world, f.data, object) & FLAG_MOVEMENT_DISABLED != 0
}

/// `CSSubActionHandler::AttackPrepare`'s turn-attack branch (0x007A6150 at 0x007A62C4, read 2026-11-06): a melee attacker whose
/// apr_base `HasTurnAttacks` is set (`GetAppearanceHasTurnAttacks` 0x006A8AA0) and whose target's strike point (slot 0x74 from
/// its place) lies between 45 and 135 degrees off its facing, both ends taken (|angle - 90| <= 45: the x87 compare's `<` and
/// `==` read together, DAOLib 2920c1d), attacks with the side turn ([`attack_pending_turn`], sub-action 13) in place of the turn
/// to face and the swing (39 and 1).
pub fn turn_attack_wanted(f: &Functions<'_>, attacker: u32, target: u32) -> bool {
    let (Some(a), Some(data)) = (f.world.get(attacker), f.data) else {
        return false;
    };
    // 0x007A62C4 `CALL GetAppearanceHasTurnAttacks`, 0x007A62CB `JZ 0x007a6348` (the turn and the swing).
    if f.world.get(target).is_none() || !crate::world::creature::appearance_has_turn_attacks(data, a.appearance) {
        return false;
    }
    let (here, orientation) = (a.position, a.orientation);
    let aim = crate::game::combat::melee_ring::striking_point(f, target, here);
    // 0x007A62FE `Vector3::Normalized` of the way to the striking point (its (1, 0, 0) where there is none), 0x007A630F
    // `AngleBetweenUnitDegrees(+0x130, ..)`, 0x007A631F `FSUB double [0x00b02cc0]` (90), `FABS`, 0x007A6337 `FCOMP float
    // [0x00b1d57c]` (45), 0x007A633F `TEST AH, 0x41; JNP 0x007a640c` (the side attack when below or equal).
    let angle = orientation.angle_between_unit_degrees((aim - here).normalized());
    (angle - 90.0).abs() <= 45.0
}

/// A creature's head height where it has no model or no `head` node (0x00B0F44C).
pub const DEFAULT_HEAD: f32 = 1.75;

/// The mask of `Combat::LineOfSight`'s ray at a creature (0x0067C896 `PUSH 0x24`): placeables and static geometry.
pub const CREATURE_SIGHT_MASK: u32 = 0x24;
/// The mask of its ray at anything else (0x0067C750 at 0x0067C8D9, `MOV dword ptr [ESP + 0x18], 0x4`): placeables alone, unless the target
/// is a door [`has_los_mask`] holds for (0x0067C8EE, [`CREATURE_SIGHT_MASK`]).
pub const PLACEABLE_SIGHT_MASK: u32 = 4;

/// The well-known variable 12 (`ScriptVariableNames::RegisterWellKnown` 0x004E85C0, at 0x004E86EB the name at 0x00AF1220):
/// an area transition's destination area.
pub const PLC_AT_DEST_AREA_TAG: &str = "PLC_AT_DEST_AREA_TAG";

/// `CCPlaceable::HasLosMask` (0x0074D250): a door (BaseType +0x638 is 1, 0x0074D28E) whose local string 12
/// ([`PLC_AT_DEST_AREA_TAG`], `ForScript_GetLocalString` 0x00702EF0 with the key {0, 12}; empty where it has none) is not empty
/// (0x0074D2C5) and is not "none" in any case (`EqualsNoCase`, 0x0074D2F7; the answer at 0x0074D32A): an area transition. The ray of
/// `Combat::LineOfSight` at it then takes static geometry too (0x0067C8EC), and its use spot's door extra is 0.25
/// (`GetPatchUseSpot` 0x0074E3AC). The test of the embedded variable table at 0x0074D29C (this + 0x2E0 null, only for a null
/// placeable) has no case in an object that exists. The door is the object's `base_type` state, where the host gives one.
pub fn has_los_mask(o: &crate::world::Object) -> bool {
    o.kind == crate::world::ObjectType::Placeable
        && o.state.get("base_type").copied() == Some(1)
        && o.locals
            .strings
            .get(PLC_AT_DEST_AREA_TAG)
            .is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
}

/// The ray `Combat::LineOfSight` (0x0067C750) casts: from `from` to `to` under `mask`, through `CCArea::LineOfSightRaised`
/// (0x0067C610), which lets a blocking hit within 0.1 m of `end` (the unraised end) through. The object it ignores is the
/// target (its argument 3, which every caller passes as the target's id).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightRay {
    pub from: Vec3,
    pub to: Vec3,
    pub end: Vec3,
    pub mask: u32,
}

/// `Combat::LineOfSight`'s ray from `attacker` to `target` (0x0067C750; DAOLib dev/COMBAT.md, the attack's sight test), with the
/// sideways shift `shift` (`CCCombatData::RangedSightOffset` 0x007C3680 of the attacker's, [`ranged_sight_offset`]).
/// - The start: `start` where the caller gives one (0x0067C789, a use spot's ground, `CCPlaceable::MeleeRingSpot` 0x0074F240),
///   as given. Else the attacker's place; for a creature (0x0067C7B1) moved along its right by `shift`: the right is
///   normalize(normalize(dir) x (0, 0, 1)) (0x0067C7D7, the cross, 0x0067C827), each `Vector3::Normalized` (0x00451A30,
///   [`crate::math::angle::normalized`]) giving (1, 0, 0) for a vector of squared length 1e-6 or less, so a target straight above
///   or below shifts it along +x and one at the same place along -y.
/// - A creature target (0x0067C88C not taken): to its place raised by its own `GetHeight(1)` (0x0067C89A), the start raised by
///   the attacker's (0x0067C8AC), mask 0x24; the end is the target's unraised place.
/// - Anything else (0x0067C8D0): to its slot 29 strike point from the start (0x0067C928, a placeable's
///   [`placeable_strike_point`]), unraised, the start raised by the attacker's `GetHeight(1)` (0x0067C90D); mask 4, or 0x24
///   for a placeable (0x0067C8E1) that [`has_los_mask`] holds for.
///
/// The heights are `GetHeight(1)` (`CCCreature::GetHeight` 0x006A1A30, [`head_height`]).
pub fn sight_ray(
    attacker: &crate::world::Object,
    target: &crate::world::Object,
    start: Option<Vec3>,
    shift: f32,
) -> SightRay {
    use crate::world::ObjectType;
    let from = start.unwrap_or_else(|| {
        let a = attacker.position;
        if attacker.kind != ObjectType::Creature {
            return a;
        }
        let d = (target.position - a).normalized();
        // d x (0, 0, 1) = (d.y, -d.x, 0).
        let right = Vec3::new(d.y, -d.x, 0.0).normalized();
        a + right * shift
    });
    let (Vec3 { x, y, z }, head) = (from, head_height(attacker));
    sight_ray_from(Vec3::new(x, y, z + head), target)
}

/// [`sight_ray`] from a start already raised by the attacker's `GetHeight(1)`: the target's end, its unraised end and the
/// mask, by what the target is (0x0067C88C, 0x0067C8E1, 0x0067C8EC).
pub fn sight_ray_from(from: Vec3, target: &crate::world::Object) -> SightRay {
    use crate::world::ObjectType;
    if target.kind == ObjectType::Creature {
        let Vec3 { x, y, z } = target.position;
        return SightRay {
            from,
            to: Vec3::new(x, y, z + head_height(target)),
            end: target.position,
            mask: CREATURE_SIGHT_MASK,
        };
    }
    let point = if target.kind == ObjectType::Placeable {
        placeable_strike_point(target)
    } else {
        target.position
    };
    SightRay {
        from,
        to: point,
        end: point,
        mask: if has_los_mask(target) {
            CREATURE_SIGHT_MASK
        } else {
            PLACEABLE_SIGHT_MASK
        },
    }
}

/// `CCCreature::GetHeight(1)` (0x006A1A30, slot 0x1B0, the argument 1 at 0x006A1A69 sending it past the appearance's height):
/// the `head` node's height above the model's place as the host last posed it (`CreatureData::head`, 0x006A1AF6 found), else
/// [`DEFAULT_HEAD`] (no model, no animation base, no such node: 0x006A1A8F, 0x006A1A9D, 0x006A1AAE, 0x006A1AF6). An object that
/// is no creature has no head (its own `GetHeight` ignores the argument; [`crate::world::objects::get_height`]): 0 here, as no
/// caller asks it of one.
pub fn head_height(o: &crate::world::Object) -> f32 {
    if o.kind != crate::world::ObjectType::Creature {
        return 0.0;
    }
    o.creature.head.unwrap_or(DEFAULT_HEAD)
}

/// A placeable's slot 29 point (`CCPlaceable::GetStrikePoint` 0x0074D580): its place, unless its model has a node for crust
/// hook 1 (`Object::FindCrustHookNode(1)`, slot 0x7C at 0x0074D5C2: the first node of the hook), whose world place then
/// replaces it ([`crate::world::doors::aim_point`]). The nodes are the host's (`CreatureData::crust_nodes`, as it last posed
/// the model, by hook id in the model's order); with no model there are none (0x0074D5AF, 0x0074D5B9).
pub fn placeable_strike_point(o: &crate::world::Object) -> Vec3 {
    let node = o
        .creature
        .crust_nodes
        .iter()
        .find(|(hook, _)| *hook == 1)
        .map(|&(_, Vec3 { x, y, z })| [x, y, z, 1.0]);
    crate::world::doors::aim_point(o.position, node)
}

/// `CCCombatData::RangedSightOffset` (0x007C3680) of a creature: 0.35 m for a main hand of bitm `Type` 6 (a bow or crossbow),
/// 0.5 m for 5 (a staff), else 0, and 0 unless its weapons are drawn (the gate 0x007C34C0, `weapons_drawn`).
pub fn ranged_sight_offset(f: &Functions<'_>, creature: u32) -> f32 {
    let drawn = f.world.get(creature).is_some_and(crate::world::creature::weapons_drawn);
    match f.main_hand_type(creature) {
        // 0x007C3680: Type 6.
        Some(6) if drawn => 0.35,
        // 0x007C3680: Type 5.
        Some(5) if drawn => 0.5,
        _ => 0.0,
    }
}

/// A placeable's BaseType (`placeable_types.BaseType`, the byte +0x638) of a door, which blocks sight (the compare at 0x0067A676).
pub const SIGHT_BLOCKING_DOOR: i32 = 1;

/// The other placeable BaseType that blocks sight (the compare at 0x0067A67A).
pub const SIGHT_BLOCKING_BASE_TYPE: i32 = 8;

/// `CCPlaceable::BlocksSight` (0x0067A670): whether a placeable of BaseType `base_type` (the byte +0x638; None where its
/// appearance has no `placeable_types` row) blocks sight: a door ([`SIGHT_BLOCKING_DOOR`]) or [`SIGHT_BLOCKING_BASE_TYPE`],
/// nothing else.
pub fn placeable_blocks_sight(base_type: Option<i32>) -> bool {
    matches!(base_type, Some(SIGHT_BLOCKING_DOOR | SIGHT_BLOCKING_BASE_TYPE))
}

/// What the closest hit of `CCArea::LineOfSight`'s ray (0x0067C3F0) does to the sight, true where it lets it through: a hit
/// whose shape is not a placeable's (its group bits lack 4, 0x0067C4B2), the level's included, blocks; a placeable's lets it
/// through when it is the object ignored (0x0067C4BB) or does not block sight (`CCPlaceable::BlocksSight` 0x0067A670, a door
/// or base type 8; 0x0067C4D6), and blocks when no placeable is found for it (`GetPlaceableById` null, 0x0067C4CB). `owner` is
/// the placeable found, with whether it blocks sight.
pub fn line_of_sight_passes(placeable_shape: bool, owner: Option<(u32, bool)>, ignore: u32) -> bool {
    placeable_shape && owner.is_some_and(|(id, blocks)| id == ignore || !blocks)
}

/// How near the unraised end a blocking hit lets the sight through anyway (the double 0.1 at 0x00AE7D70, `FCOMP` at
/// 0x0067C6CC), metres.
pub const RAISED_END_REACH: f64 = 0.1;

/// `CCArea::LineOfSightRaised` (0x0067C610): the sight `CCArea::LineOfSight` (0x0067C3F0) answers along the raised ray
/// (`passes`), or seen anyway where the point that ray hit (`hit`) is strictly within [`RAISED_END_REACH`] of `end`, the
/// unraised end (the distance stored as a float at 0x0067C6C4 and compared with the double; a NaN is not within, the `JP`
/// at 0x0067C6D7). The result is the two ORed (0x0067C6DE, 0x0067C6EB). `CCArea::LineOfSight` writes the hit only where it
/// blocks (0x0067C4DD); the zero the point starts as (0x0067C619) is measured only where `passes` already decides.
pub fn line_of_sight_raised(passes: bool, hit: Vec3, end: Vec3) -> bool {
    f64::from(hit.distance(end)) < RAISED_END_REACH || passes
}

/// [`sight_ray`] from `attacker` to `target` with no start given, the shift its own; none where either is gone or the attacker
/// is in no area (`Combat::LineOfSight` answers false at 0x0067C77D: its slot 0xA0, the area, null).
pub fn attack_sight_ray(f: &Functions<'_>, attacker: u32, target: u32) -> Option<SightRay> {
    let (a, t) = (f.world.get(attacker)?, f.world.get(target)?);
    f.world.get(a.area)?;
    Some(sight_ray(a, t, None, ranged_sight_offset(f, attacker)))
}

/// `Combat::LineOfSightToPoint` (0x0067C700, cdecl: creature, point, ignore id): the ray from the creature's place to a point,
/// both ends raised by 1.8 (the float at 0x00AFEBA0, passed twice to `CCArea::LineOfSightRaised` 0x0067C610 at 0x0067C73A),
/// under mask 0x24, the point the unraised end a hit near which is let through. None where the creature is gone or in no area
/// (its slot 0xA0 null, 0x0067C713: false). The ignore id is the caller's; [`NO_IGNORE`] is the -1 of AimWait (0x007A252D).
pub fn point_sight_ray(world: &crate::world::World, creature: u32, point: Vec3) -> Option<SightRay> {
    let a = world.get(creature)?;
    world.get(a.area)?;
    let raised = |Vec3 { x, y, z }: Vec3| Vec3::new(x, y, z + crate::game::combat::perception::EYE_HEIGHT);
    Some(SightRay {
        from: raised(a.position),
        to: raised(point),
        end: point,
        mask: CREATURE_SIGHT_MASK,
    })
}

/// The ignore id AimWait passes `Combat::LineOfSightToPoint` (-1, 0x007A252D): no object is ignored.
pub const NO_IGNORE: u32 = u32::MAX;

/// `Vector::Elevation` (0x004EE5A0) of `to - from`, in degrees, signed ([`crate::math::angle::elevation`]).
fn elevation(from: Vec3, to: Vec3) -> f32 {
    (to - from).elevation()
}

/// The swing's first-run tests after the target is found: striking reach, then the elevation, then `Combat::LineOfSight`
/// (0x0067C750, [`attack_sight_ray`] through `Data::attack_line_of_sight`; seen where the host has no collision). The elevation
/// (0x007A88AF-0x007A88FE) is of the target's position less the attacker's (both +0x120, not the striking point),
/// normalized (0x00451A30): `Vector::Elevation` (0x004EE5A0) is atan2(z, h) × 57.29582595825195 (the double at
/// 0x00AF0E50), its FABS compared with 60; more fails.
fn swing_may_strike(f: &Functions<'_>, attacker: u32, target: u32) -> bool {
    if !in_striking_reach(f, attacker, target) {
        return false;
    }
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    if elevation(a.position, t.position).abs() > MOST_ELEVATION {
        return false;
    }
    // 0x007A8913 `JZ`: the swing's sight, `LineOfSight(attacker, target, targetId, 0)`.
    let Some(ray) = attack_sight_ray(f, attacker, target) else {
        return false;
    };
    f.data
        .and_then(|d| d.attack_line_of_sight(ray.from, ray.to, target, ray.end, ray.mask))
        .unwrap_or(true)
}

// How a melee swing is timed, as the swing's play call `0x006A41A0` (called by `CSSubActionHandler::Swing`, `0x007A87C0`,
/// which then waits the returned time out: `0x007A1AE0`, the sub-action's +0x14 less the time elapsed) works it out from
/// the clip's length `L` and the time the scripts asked for with `SetAttackDuration`, `D` (the combat record's +0x64, only
/// a humanoid with a weapon has one):
/// - with a `D` above 0: the fade in is a fifth of `D` (`0x00694FE0` of the blend -2.0), the clip's speed is
///   `(L - 0.2 D) / D` and the swing lasts `D`;
/// - without: the clip plays at speed 1 with a fade of a fifth of `L`, and the swing lasts `L - 0.2 L`.
///
/// So a swing starts the next one `D` after its own start plus the engine's two updates (the wait's end, then the command
/// ending at the next step, `0x0073D320`), which is vanilla's 1.92 s for Alistair's `D` of 1.9; DAOParagonEngine #213.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwingTiming {
    /// The swing's time, seconds: what the command waits.
    pub seconds: f32,
    /// The clip's speed.
    pub speed: f32,
    /// The clip's fade in, seconds; none where the creature has no clip to play.
    pub fade: Option<f32>,
}

/// `Animation::BlendLength` (0x00694FE0) of a time in milliseconds with the blend code -2.0, the one the swing's play passes
/// (0x006A41A0): a fifth, in integer arithmetic as the exe divides (0x00694FE4 `MOV ECX, 0x14`, 0x00695015 `IMUL ECX`,
/// 0x0069501A `MOV EAX, 0x51eb851f` / `IMUL ECX` / `SAR EDX, 0x5` / `SHR EAX, 0x1f` / `ADD EAX, EDX`: ms x 20 / 100, truncated
/// toward 0).
pub fn blend_length_ms(ms: i32) -> i32 {
    crate::game::performing::blend_length(ms, crate::game::performing::BLEND_CODE_FIFTH)
}

/// [`SwingTiming`] for a clip of `length` seconds (none: the creature has none to play) and the scripts' `duration` (none
/// or not above 0: not set). The times are the exe's whole milliseconds: the scripts' `SetAttackDuration` stores
/// `trunc(seconds x 1000.0)` (0x00659D30, DAOLib dev/script_commands/objects.md) and the clip's length is its node's in
/// milliseconds (`AnimationLength`, `ftol`), both [`crate::ai::ai_slice::ms_of`]. `PlayAttackAnimationRow` (0x006A41A0, read
/// 2026-11-06) gates the scripts' time by its value alone (`[+0xC60]+0x64 > 0`), whatever the creature: with it the fade is
/// `BlendLength(D)`, the speed `(L - BlendLength(D)) / D` and the swing lasts `D`; without it the fade is `BlendLength(L)`,
/// the speed 1 and the swing lasts `L - BlendLength(L)` ([`blend_length_ms`]).
pub fn swing_timing(duration: Option<f32>, length: Option<f32>, fallback: f32) -> SwingTiming {
    let whole = |seconds: f32| crate::ai::ai_slice::ms_of(seconds) as i32;
    let secs = crate::ai::movement::ms_seconds;
    let asked = duration.map(whole).filter(|d| *d > 0);
    match (asked, length.map(whole)) {
        (Some(d), Some(l)) => {
            let blend = blend_length_ms(d);
            SwingTiming {
                seconds: secs(d),
                speed: (l - blend) as f32 / d as f32,
                fade: Some(secs(blend)),
            }
        }
        (None, Some(l)) => {
            let blend = blend_length_ms(l);
            SwingTiming {
                seconds: secs(l - blend),
                speed: 1.0,
                fade: Some(secs(blend)),
            }
        }
        (Some(d), None) => SwingTiming {
            seconds: secs(d),
            speed: 1.0,
            fade: None,
        },
        (None, None) => SwingTiming {
            seconds: fallback,
            speed: 1.0,
            fade: None,
        },
    }
}

/// The swing's impact (the exe's `0x006A6080`): `EVENT_TYPE_ATTACK_IMPACT` queued, due now, for
/// each hand that attacks, to the attacker's script: creator the attacker, object 0 the attacker
/// and 1 the target, int 0 the hand's result and 1 its damage effect's id; its target field the
/// target, as the engine's, and delivered to the attacker (`World::queue_to`). The weapons'
/// on-hit events are `item_props::landed_blow`'s.
pub fn attack_impact(world: &mut World, attacker: u32, target: u32, swing: &Swing) {
    for hand in swing.hands.iter().filter(|h| h.result != 0) {
        let mut e = EventData::new(ATTACK_IMPACT);
        e.creator = attacker;
        e.target = target;
        e.objects = vec![attacker, target];
        e.ints = vec![hand.result, hand.effect];
        let at = world.now;
        world.queue_to(
            attacker,
            Queued {
                at,
                event: e,
                script: None,
            },
        );
    }
}

/// syncdeathanimations (table 102); the unsynchronized deaths (table 103).
pub const TABLE_SYNC_DEATH: i32 = 102;
/// The positional rows of table 102 a script may name (CommandDeathBlow's type 19 to 23).
const POSITIONAL_FIRST: i32 = 19;
const POSITIONAL_LAST: i32 = 23;

/// Whether a creature is humanoid as combat has it (`IsHumanoid`, `0x00666450`): its apr_base `CombatModelTree` contains
/// "combat_humanoid" (not its ModelType, so genlocks and hurlocks are).
pub fn combat_humanoid(f: &Functions<'_>, creature: u32) -> bool {
    combat_humanoid_look(f, f.world.get(creature).map_or(0, |o| o.appearance))
}

/// [`combat_humanoid`] of an apr_base row.
pub fn combat_humanoid_look(f: &Functions<'_>, appearance: i32) -> bool {
    f.data
        .and_then(|d| d.m2da_string(TABLE_APPEARANCE, "CombatModelTree", appearance, ""))
        .is_some_and(|tree| tree.contains("combat_humanoid"))
}

/// What [`deathblow_choice`] answers where the start handler refuses (the weapon class test): no kill, no clip.
pub const DEATHBLOW_REFUSED: i32 = -1;

/// A deathblow's start as `Commands::DeathblowStart` (0x00745E10) decides it: the row of table 102 its attacker plays (0: the
/// attacker plays animation 107 and a victim dies table 103's plain row 1; [`DEATHBLOW_REFUSED`]: nothing at all), the
/// placement, and the creature it kills.
#[derive(Clone, Debug, PartialEq)]
pub struct DeathblowChoice {
    pub row: i32,
    /// The large creature's spot (1 to 5), 0 for none: [`script_placement`] for a script's type, else the Position looked up
    /// with, which a row found or not keeps (0x0074606B, 0x0074618F).
    pub placement: i32,
    /// The creature the blow kills (the handler's EDI at 0x0074619E): none where there is no target creature, where it is the
    /// attacker itself, or where the automatic choice finds it already under a death effect.
    pub victim: Option<u32>,
    /// What decided it, for the log.
    pub why: String,
}

/// The row of table 102 a deathblow plays and whom it kills (the start handler `0x00745E10`, its disassembly read 2026-11-06;
/// `CombatAnimTable::PickRandomAnimation` 0x00A3A510 for the rows a key finds and `rand() % n`, [`pick_random_animation`]):
/// - **The target** is `GetCreatureById` of the command's object 0 (0x00745EE6), none where that is the attacker (0x00745EDB).
/// - **A script's type** (`kind` not 0) is the row itself, with no test of the target (the jump at 0x00745F00 to 0x00746180).
/// - **The automatic choice** first tests the attacker's main hand (0x00745F06-0x00745F3D): a PiercingType (table 6) other than
///   1 (blade, the table's 1) or 2 (blunt, its 0) refuses the blow. With no target the row is looked up at once, everything of
///   the target's 0 (0x00745F4E). Else, in order:
///   - the target's current command (`GetCurrentCommand` 0x0073C5F0, finished or not) static (+0xC) and not ExecuteEffect (type
///     byte +2 not 0x20): the plain death (0x00745F5B-0x00745F68 to 0x0074618F);
///   - its top effect a valid death-duration one (`SEffectsHolder::HasTopDeathEffect(0)` 0x0079F4A0): no row and no kill
///     (0x00745F79, 0x00746178);
///   - its playing animation's anim_base state 1 (`GetAnimState` 0x005CA710 of `GetPlayingAnimation` 0x006956B0): the plain
///     death (0x00745F92); `target_playing` is the host's row of it;
///   - else the row [`pick_random_animation`] finds for `Partsbased` (1 with the gore option, `gore`, and a non-empty
///     `Neck_Model` in the target's apr_base row; the option's byte 0x00838210 is not identified, the game's default is on),
///     `PiercingType`, `Position`,
///     `Appearance` (0 for a combat-humanoid target; else apr_base `ValidDeathBlows`: below 0 no row, 0 or 1 itself, 2 is 1 with
///     Position `max(FindDeathblowSyncPlacement, 1)`, [`deathblow_position`]) and `WeaponWield` (the attacker's weapon style, 0
///     at a Position).
/// - `target_look` is the host's apr_base row for a target the world has none for; `standin` the host's (piercing, style) for a
///   creature whose weapons the script world does not hold.
pub fn deathblow_choice(
    f: &Functions<'_>,
    attacker: u32,
    target: u32,
    kind: i32,
    gore: bool,
    standin: Option<(i32, i32)>,
    target_look: Option<i32>,
    target_playing: Option<i32>,
    rand: &mut dyn FnMut() -> u32,
) -> DeathblowChoice {
    let victim = (target != attacker).then_some(target).filter(|&t| {
        f.world
            .get(t)
            .is_some_and(|o| o.kind == crate::world::ObjectType::Creature)
    });
    let choice = |row: i32, placement: i32, victim: Option<u32>, why: String| DeathblowChoice {
        row,
        placement,
        victim,
        why,
    };
    if kind != 0 {
        return choice(kind, script_placement(kind), victim, "the script's row".into());
    }
    let Some(data) = f.data else {
        return choice(0, 0, victim, "no data".into());
    };
    let piercing = match f.main_hand_piercing(attacker).or(standin.map(|s| s.0)) {
        Some(2) => 0,
        Some(1) => 1,
        // The class test (0x00745F29..0x00745F3D): a main hand with no item, or one whose PiercingType (0x007532A0) is neither
        // 1 nor 2, ends the handler there (0x00746456: answer 0), no kill and no clip.
        other => return choice(DEATHBLOW_REFUSED, 0, None, format!("main-hand PiercingType {other:?}")),
    };
    let style = match (f.weapon_style(attacker), standin) {
        (0, Some((_, wield))) => wield,
        (style, _) => style,
    };
    let Some((t, o)) = victim.and_then(|t| Some((t, f.world.get(t)?))) else {
        let (row, key) = sync_death_match(data, 0, piercing, 0, 0, style, rand);
        return choice(row, 0, None, format!("no target: {key}"));
    };
    if o.current
        .as_ref()
        .is_some_and(|c| c.is_static && c.kind != crate::game::commands::EXECUTE_EFFECT)
    {
        return choice(0, 0, victim, "the target's current command is static".into());
    }
    if crate::game::effects::has_top_death_effect(o, false) {
        return choice(0, 0, None, "the target is under a death effect".into());
    }
    // `GetAnimState` (0x005CA710) of the target's playing animation: a state of 1 sends the choice to the plain death (0x00745F8F).
    if target_playing.is_some_and(|a| crate::animation::rows::is_lying(data, a)) {
        return choice(0, 0, victim, "the target's animation is of state 1".into());
    }
    // The target's apr_base row: the script world's, else the host's (a template with no Appearance field leaves the world's at 0).
    let appearance = Some(o.appearance).filter(|a| *a != 0).or(target_look).unwrap_or(0);
    let neck = data
        .m2da_string(TABLE_APPEARANCE, "Neck_Model", appearance, "")
        .is_some_and(|n| !n.is_empty());
    let partsbased = i32::from(gore && neck);
    let (mut position, mut look) = (0, 0);
    if !combat_humanoid_look(f, appearance) {
        match data
            .m2da_int(TABLE_APPEARANCE, "ValidDeathBlows", appearance, "")
            .unwrap_or(-1)
        {
            v if v < 0 => {
                let tree = data.m2da_string(TABLE_APPEARANCE, "CombatModelTree", appearance, "");
                return choice(
                    0,
                    0,
                    victim,
                    format!("ValidDeathBlows {v} (appearance {appearance}, combat tree {tree:?})"),
                );
            }
            2 => {
                look = 1;
                // At least the first spot: `max(FindDeathblowSyncPlacement, 1)` (0x00746069-0x00746071).
                position = deathblow_position_of(f, attacker, t, appearance).max(1);
            }
            v => look = v,
        }
    }
    let wield = if position == 0 { style } else { 0 };
    let (row, key) = sync_death_match(data, partsbased, piercing, position, look, wield, rand);
    choice(row, position, victim, key)
}

/// Table 102's row for a deathblow's five columns ([`pick_random_animation`]; 0 for none), and the key.
///
/// The rows are read as `Load` (0x00A3B240) reads them, here at each lookup where the exe reads them once: the row IDs from
/// 1 up to, not including, the table's row count (the counter from 1, `JL` at 0x00A3B4D4 against the table's slot 5), a row
/// filed only where `ReadRowColumns` (0x00A3AEF0) answers true for all three of its lists, the table's getter answering for
/// every cell (the `AND`s at 0x00A3B3A6 and 0x00A3B3B5; the `JZ` at 0x00A3B3B7 skips the row otherwise).
fn sync_death_match(
    data: &dyn crate::world::game::Data,
    partsbased: i32,
    piercing: i32,
    position: i32,
    look: i32,
    wield: i32,
    rand: &mut dyn FnMut() -> u32,
) -> (i32, String) {
    let count = data.m2da_rows(TABLE_SYNC_DEATH, "").unwrap_or(0);
    let rows: Vec<(i32, SyncDeathKey)> = (1..count)
        .filter_map(|r| {
            let [piercing, position, look, wield, partsbased] =
                crate::game::swing::CombatAnimTable::read_table_row_columns(
                    data,
                    TABLE_SYNC_DEATH,
                    r,
                    ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"],
                )?;
            let key = SyncDeathKey {
                piercing,
                position,
                look,
                wield,
                partsbased,
            };
            Some((r, key))
        })
        .collect();
    let wanted = SyncDeathKey {
        piercing: piercing as u32,
        position: position as u32,
        look: look as u32,
        wield: wield as u32,
        partsbased: partsbased as u32,
    };
    let (row, n) = pick_random_animation(&rows, wanted, rand);
    let key = format!(
        "Partsbased {partsbased} PiercingType {piercing} Position {position} Appearance {look} WeaponWield {wield}: {n} rows"
    );
    (row, key)
}

/// A row's or a lookup's columns of table 102 in the deathblow handler's `CombatAnimTable` (`CSCommandHandler::Initialize`
/// 0x00747480 loads it, `Load` 0x00A3B240): the first field PiercingType (0x97F088C1), the second Position (0x0868DFA9),
/// Appearance (0x052BEA01) and WeaponWield (0x1DE44006) in that order, the third Partsbased (0x79D3E5B1).
/// `Commands::DeathblowStart` (0x00745E10) fills its three lists the same way round (0x007460DB to 0x0074613F).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncDeathKey {
    pub piercing: u32,
    pub position: u32,
    pub look: u32,
    pub wield: u32,
    pub partsbased: u32,
}

/// The fields' widths of the deathblow table (`ComputeColumnWidths` 0x00A3AE10, each column [`crate::game::swing::column_bit_width`]
/// of its largest value among the rows), and the packing by them.
struct SyncDeathWidths {
    piercing: u32,
    position: u32,
    look: u32,
    wield: u32,
    partsbased: u32,
}

impl SyncDeathWidths {
    fn of(rows: &[(i32, SyncDeathKey)]) -> Self {
        let width = |column: fn(&SyncDeathKey) -> u32| {
            crate::game::swing::column_bit_width(rows.iter().map(|(_, k)| column(k)).max().unwrap_or(0))
        };
        Self {
            piercing: width(|k| k.piercing),
            position: width(|k| k.position),
            look: width(|k| k.look),
            wield: width(|k| k.wield),
            partsbased: width(|k| k.partsbased),
        }
    }

    /// The second field's width, its three columns' summed (`ComputeColumnWidths`, 0x00A3AE10).
    fn second(&self) -> u32 {
        self.position + self.look + self.wield
    }

    /// `PackBitList` (0x00A3A3B0) of the second field: each column shifted by the field's bits left after it, unmasked.
    fn pack_second(&self, k: &SyncDeathKey) -> u32 {
        k.position.wrapping_shl(self.look + self.wield) | k.look.wrapping_shl(self.wield) | k.wield
    }

    /// `PackKeyFromLists` (0x00A3A440): `PackKey` (0x00A3A340) of the three fields, the first above the second above the
    /// third, unmasked and shifted by x86's low five bits.
    fn pack(&self, k: &SyncDeathKey) -> u32 {
        k.piercing.wrapping_shl(self.second() + self.partsbased)
            | self.pack_second(k).wrapping_shl(self.partsbased)
            | k.partsbased
    }
}

/// `CombatAnimTable::PickRandomAnimation` (0x00A3A510): the row of table 102 for `key` among `rows` (row number and
/// columns, in the table's order), and how many rows the key's list holds. The key is packed (`PackKeyFromLists`
/// 0x00A3A440) and its list picked from ([`pick_random_row`], 0x00A3A4A0). The list is the one `Load` (0x00A3B240) filed under
/// that packed key: it files each row under every key of the fields' widths where
/// - the row's PiercingType bits are all among the key's (`(row & key) == row`, 0x00A3B5F4), so a key of 1 takes the
///   rows of 0 too,
/// - its packed Position, Appearance and WeaponWield are the key's exactly (0x00A3B5FB),
/// - its Partsbased shares a bit with the key's, or is the key's, or is 0 under a key not 0 (0x00A3B6AA to 0x00A3B726), so
///   the rows of 0 serve a key of 1 too,
///
/// the rows in the order of their own packed keys (the map walked in key order) and the table's within one. A packed key
/// past every field's width (a value too wide spilling over the top) is none `Load` filed: no list, 0; one too wide for its
/// field but not the whole key runs into the field above and is looked up as the fields it reads back as.
pub fn pick_random_animation(
    rows: &[(i32, SyncDeathKey)],
    key: SyncDeathKey,
    rand: &mut dyn FnMut() -> u32,
) -> (i32, usize) {
    let widths = SyncDeathWidths::of(rows);
    let packed = widths.pack(&key);
    let low = |bits: u32| 1u32.checked_shl(bits).map_or(u32::MAX, |b| b - 1);
    let total = widths.piercing + widths.second() + widths.partsbased;
    if packed.checked_shr(total).unwrap_or(0) != 0 {
        return (pick_random_row(&[], rand), 0);
    }
    let parts = packed & low(widths.partsbased);
    let second = packed.checked_shr(widths.partsbased).unwrap_or(0) & low(widths.second());
    let piercing = packed.checked_shr(widths.second() + widths.partsbased).unwrap_or(0);
    let mut filed: Vec<&(i32, SyncDeathKey)> = rows
        .iter()
        .filter(|(_, r)| {
            // Signed: a shared top bit alone is not above 0 (`TEST` / `JG` at 0x00A3B6AA).
            let shared = ((r.partsbased & parts) as i32) > 0;
            r.piercing & piercing == r.piercing
                && widths.pack_second(r) == second
                && (shared || r.partsbased == parts || (parts != 0 && r.partsbased == 0))
        })
        .collect();
    // The row lists' map is a `std::map<int, ...>`: walked in the keys' signed order.
    filed.sort_by_key(|(_, r)| widths.pack(r) as i32);
    let list: Vec<i32> = filed.iter().map(|(row, _)| *row).collect();
    (pick_random_row(&list, rand), list.len())
}

/// `CombatAnimTable::PickRandomRow` (0x00A3A4A0): of a key's `list`, none answers 0 (0x00A3A505); one, its row with no draw
/// (`CMP ESI,0x1 / JBE` at 0x00A3A4CC skips the rand() call); more, the row at `rand() % n` (`DIV ESI` 0x00A3A4D5).
fn pick_random_row(list: &[i32], rand: &mut dyn FnMut() -> u32) -> i32 {
    match list.len() {
        0 => 0,
        1 => list[0],
        n => list[rand() as usize % n],
    }
}

/// A large creature's sync placement table row (`GdaTables::GetSyncPlacement` 0x005CA7B0, tables 118 to 122,
/// `synclargecreatures1` to `5`, a row per apr_base ID): where an attacker stands to finish it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncRow {
    /// `Percentage` (0x414A699C): the row exists for the search only above 0.
    pub percentage: f32,
    /// `Distance` (0x909085DA): from the target, along its orientation turned by `angle_targ`.
    pub distance: f32,
    /// `AngleTarg` (0x85FFD766), degrees.
    pub angle_targ: f32,
}

/// `s_deathblowSyncMaxDistance` (0x00C02208): the most an attacker may stand from a spot, metres.
const DEATHBLOW_SYNC_MAX_DISTANCE: f32 = 1.5;
/// The search's first `best` (0x00B07ECC), a squared distance.
const DEATHBLOW_SYNC_FIRST_BEST: f32 = 65505.0;
/// Table 118, the first of the five (`GetSyncPlacement(i + 0x75)` for i = 1 to 5).
const TABLE_SYNC_PLACEMENT: i32 = 118;

/// Which of a large creature's five sync spots a deathblow's attacker stands at (`CCCreature::FindDeathblowSyncPlacement` 0x006A3780),
/// 0 for none. In order from table 118: a row missing or with a `Percentage` of 0 or less ends the search (0x006A37E1: it does not
/// go on to the next table) with the best so far; the spot is the target's position plus its orientation turned by `-AngleTarg`
/// about +Z, times `Distance`; its squared distance (x, y and z) from the attacker must be under 1.5 m squared and the nearest
/// so far to count, and a spot within the attacker's own radius squared is taken at once. The turn is
/// `Quaternion::FromYawPitchRoll(-AngleTarg, 0, 0)` (0x006A37A5) of `FromAxisAngle` (0x004CBC40) about unit Z by the yaw: for a
/// positive yaw a counter-clockwise turn (its +Y goes to (-sin, cos), as `Quaternion::Yaw` 0x004EE310 reads it), so -`AngleTarg`
/// turns clockwise by `AngleTarg`, `RotateVector` (0x004CB6D0) being the standard rotation.
pub fn deathblow_position(
    attacker: Vec3,
    radius: f32,
    target: Vec3,
    orientation: Vec3,
    rows: [Option<SyncRow>; 5],
) -> u8 {
    let (mut best, mut result) = (DEATHBLOW_SYNC_FIRST_BEST, 0);
    for (i, row) in rows.into_iter().enumerate() {
        let Some(row) = row.filter(|r| r.percentage > 0.0) else {
            return result;
        };
        // 0x006A37A5 `Quaternion::FromYawPitchRoll(-AngleTarg, 0, 0)`, degrees, then `RotateVector` of the target's
        // orientation (+0x130).
        let turned = Quat::from_yaw_pitch_roll(-row.angle_targ, 0.0, 0.0).rotate(orientation);
        let d2 = (target + turned * row.distance).distance_squared(attacker);
        if d2 < DEATHBLOW_SYNC_MAX_DISTANCE * DEATHBLOW_SYNC_MAX_DISTANCE && d2 < best {
            (best, result) = (d2, i as u8 + 1);
            if d2 < radius * radius {
                return result;
            }
        }
    }
    result
}

/// [`deathblow_position`] for two creatures of the world: the rows are the target's apr_base ID's in tables 118 to 122, its
/// orientation the facing's (-sin, cos, 0), the radius the attacker's personal space.
fn deathblow_position_of(f: &Functions<'_>, attacker: u32, target: u32, appearance: i32) -> i32 {
    let (Some(a), Some(t), Some(data)) = (f.world.get(attacker), f.world.get(target), f.data) else {
        return 0;
    };
    let rows = std::array::from_fn(|i| {
        let table = TABLE_SYNC_PLACEMENT + i as i32;
        let float = |column: &str| data.m2da_float(table, column, appearance, "");
        Some(SyncRow {
            percentage: float("Percentage")?,
            distance: float("Distance")?,
            angle_targ: float("AngleTarg")?,
        })
    });
    i32::from(deathblow_position(
        a.position,
        per_space(f, attacker),
        t.position,
        t.orientation,
        rows,
    ))
}

/// The placement a script's deathblow type gives (0x00746180: the positional rows 19 to 23 are the large creature's spots 1 to
/// 5, whatever the target; any other type 0).
pub fn script_placement(kind: i32) -> i32 {
    if (POSITIONAL_FIRST..=POSITIONAL_LAST).contains(&kind) {
        kind - (POSITIONAL_FIRST - 1)
    } else {
        0
    }
}

impl Functions<'_> {
    /// An attack function by its number (one `arity` lists).
    pub(crate) fn attack_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            SET_ATTACK_RESULT => {
                // SetAttackResult (`ScriptCommand::SETATTACKRESULT` 0x0065DE40, read 2026-11-06): only for a creature with a
                // current command whose object 0 is not -1 (any command, finished or not); per hand the result and that
                // target; for a result other than a miss with an effect of a type (+0x24) not 0, the hand's effect is the
                // effect's own id (+0x20) and a copy is kept (`CCCombatData::StoreImpactEffect` 0x007C3840); else the
                // hand's effect is left as it was (-1 after a command's end). Disassembly: 0x0065DF14 `JZ 0x0065e00d` (no
                // creature), 0x0065DF25 (`GetCurrentCommand` null), 0x0065DF38 `CMP ESI, -0x1; JZ` (object 0 is -1); per hand
                // 0x0065DF48/0x0065DF4F +4 and +0 written, 0x0065DF51 `CMP result, 0x3; JZ`, 0x0065DF5C effect null, 0x0065DF60
                // `CMP [ECX + 0x24], 0` (its type), then 0x0065DF6A `MOV [EAX + 0x8], [ECX + 0x20]` and 0x0065DFA0 the store; the
                // off hand the same at 0x0065DFAC-0x0065E008.
                let attacker = m.pop_object()?;
                let result1 = m.pop_int()?;
                let effect1 = self.pop_effect(m)?;
                let result2 = m.pop_int()?;
                let effect2 = self.pop_effect(m)?;
                let Some(o) = self.world.get_mut(attacker) else {
                    return Ok(());
                };
                let Some(target) = o
                    .current
                    .as_ref()
                    .and_then(|c| c.objects.first().copied())
                    .filter(|t| *t != OBJECT_INVALID)
                else {
                    return Ok(());
                };
                let record = &mut o.creature.attack;
                for (hand, (result, effect)) in [(result1, effect1), (result2, effect2)].into_iter().enumerate() {
                    record.hands[hand].result = result;
                    record.hands[hand].target = target;
                    if result != RESULT_MISS && effect.kind != 0 {
                        record.hands[hand].effect = effect.id;
                        record.effects.push((effect.id, effect));
                        if record.effects.len() > KEPT_EFFECTS {
                            record.effects.remove(0);
                        }
                    }
                }
            }
            SET_ATTACK_DURATION | SET_AIM_LOOP_DURATION => {
                // SetAttackDuration, SetAimLoopDuration: seconds for the swing the host plays.
                let object = m.pop_object()?;
                let seconds = m.pop_float()?;
                if let Some(o) = self.world.get_mut(object) {
                    if command == SET_ATTACK_DURATION {
                        o.creature.attack.duration = Some(seconds);
                    } else {
                        o.creature.attack.aim_loop = Some(seconds);
                    }
                }
            }
            GET_ATTACK_IMPACT_DAMAGE_EFFECT => {
                // GetAttackImpactDamageEffect (0x0065E180): the kept effect of that id, else an
                // empty one. It is taken, not copied: the store's getter (0x007C3770, finding it by `CCCombatData::FindImpactEffect` 0x007C36E0 on the effect's id) removes the effect
                // from its list (std::remove and erase, 0x004E9640) and the command deletes it after the
                // script's copy is made, so a second impact event for the same effect (a clip with two
                // AttackImpact at one time, the bear's atk_v3) finds none and strikes for nothing; seen in
                // Eluvian, a pair of impacts and one damage.
                let attacker = m.pop_object()?;
                let id = m.pop_int()?;
                let e = self
                    .world
                    .get_mut(attacker)
                    .and_then(|o| {
                        let kept = &mut o.creature.attack.effects;
                        kept.iter().position(|(i, _)| *i == id).map(|at| kept.remove(at).1)
                    })
                    .unwrap_or_default();
                let kept = self.world.keep(EngineData::Effect(e));
                m.push(Value::Engine(Engine { kind: EFFECT, id: kept }));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the attack functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        SET_ATTACK_RESULT => 5, // SetAttackResult
        SET_ATTACK_DURATION | SET_AIM_LOOP_DURATION | GET_ATTACK_IMPACT_DAMAGE_EFFECT => 2, // SetAttackDuration, SetAimLoopDuration, GetAttackImpactDamageEffect
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::{
        EFFECT_IMPACT, GET_ATTACK_IMPACT_DAMAGE_EFFECT, SET_ATTACK_DURATION, SET_ATTACK_RESULT,
    };
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::game::commands::{ATTACK, CommandData};
    use crate::game::swing::SWING_SECONDS;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::world::ObjectType;

    /// An arrow's static ray (0x007E8C10) over `World::ClassifyHit` (0x00648B70): a placeable with an owner is struck as
    /// that object; static geometry is a wall sounding its surface, none with [`SILENT_SURFACE`]; a placeable with no
    /// owner, or a shape of neither kind (0x1000 alone), is no stop, since SweepCollision takes only kinds 1 and 2.
    #[test]
    fn classify_hit_0x00648b70_the_arrow_ray_stops_only_on_its_kinds() {
        assert_eq!(struck_by_static_ray(0x4, Some(7), 3), Some(Struck::Object(7)));
        assert_eq!(
            struck_by_static_ray(0x20, None, 3),
            Some(Struck::Wall { surface: Some(3) })
        );
        assert_eq!(
            struck_by_static_ray(0x20 | SILENT_SURFACE, None, 3),
            Some(Struck::Wall { surface: None })
        );
        assert_eq!(struck_by_static_ray(0x4, None, 3), None);
        assert_eq!(struck_by_static_ray(0x4 | 0x20, None, 3), None);
        assert_eq!(struck_by_static_ray(SILENT_SURFACE, None, 3), None);
        assert_eq!(struck_by_static_ray(SILENT_SURFACE, Some(7), 3), None);
    }

    /// `GetOffHandAttackRecord` (0x006A0170) is `AttackRecordList::Get(1)`, `GetMainHandAttackRecord` (0x006A0160)
    /// `Get(0)`: two records apart, so writing one hand's leaves the other's as it was.
    #[test]
    fn off_hand_record_is_hand_one_apart_from_the_main_hand() {
        let mut record = AttackRecord::default();
        record.hands[1] = Hand {
            result: 1,
            target: 7,
            effect: 3,
        };
        assert_eq!(record.hands[0], Hand::default(), "the main hand's record is untouched");
        record.hands[0] = Hand {
            result: 2,
            target: 9,
            effect: 4,
        };
        assert_eq!(
            record.hands[1],
            Hand {
                result: 1,
                target: 7,
                effect: 3
            },
            "the off hand's record is untouched"
        );
    }

    /// `AttackRecordList::Get` (0x00697220) makes a hand's record on first read with result 0 and target -1
    /// (0x0069725B-0x00697261): an unwritten off hand holds no attack.
    #[test]
    fn unwritten_off_hand_record_holds_no_attack() {
        let record = AttackRecord::default();
        assert_eq!((record.hands[1].result, record.hands[1].target), (0, OBJECT_INVALID));
    }

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// apr_base's PerSpace: appearance 7 a giant spider's 0.7, the rest unknown.
    struct Appearances;

    impl crate::world::game::Data for Appearances {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            // A giant spider's, every other appearance a human's.
            (table == TABLE_APPEARANCE && column == "PerSpace").then_some(if row == 7 { 0.7 } else { 0.35 })
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// EffectImpact(damage, OBJECT_INVALID, 0, 0, 0) pushed.
    fn impact(damage: f32) -> Vec<Op> {
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::Float(damage)),
            Op::Action {
                command: EFFECT_IMPACT,
                args: 5,
            },
        ]
    }

    /// An attacker whose script answers COMMAND_PENDING with SetAttackResult(self, result1,
    /// impact 5, result2, impact 9) and SetAttackDuration(self, 1.25); and its target.
    fn fight(result1: i32, result2: i32) -> (World, Table, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let attacker = world.add(ObjectType::Creature, "attacker", "attacker", area, Vec3::ZERO);
        let target = world.add(ObjectType::Creature, "target", "target", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(attacker).unwrap().script = "attacker_core".into();
        world.get_mut(target).unwrap().appearance = 7;
        // The attack command under way, as the host has it while it swings.
        world.add_command(
            attacker,
            CommandData {
                kind: ATTACK,
                ints: vec![0],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(attacker);
        let mut ops = impact(9.0);
        ops.push(Op::Const(Value::Int(result2)));
        ops.extend(impact(5.0));
        ops.push(Op::Const(Value::Int(result1)));
        ops.push(Op::Const(Value::Object(attacker)));
        ops.push(Op::Action {
            command: SET_ATTACK_RESULT,
            args: 5,
        });
        ops.push(Op::Const(Value::Float(1.25)));
        ops.push(Op::Const(Value::Object(attacker)));
        ops.push(Op::Action {
            command: SET_ATTACK_DURATION,
            args: 2,
        });
        ops.push(Op::Retn);
        let scripts = Table(HashMap::from([(
            "attacker_core".to_owned(),
            Arc::new(Script::assemble("attacker_core", ops)),
        )]));
        (world, scripts, attacker, target)
    }

    fn pending(world: &mut World, scripts: &mut Table, attacker: u32, target: u32) -> Result<Swing, i32> {
        let mut f = Functions::new(world);
        f.scripts = Some(scripts);
        attack_pending(&mut f, attacker, target, false)
    }

    fn swing_of(result: i32) -> Swing {
        Swing {
            hands: [
                Hand {
                    result,
                    target: 2,
                    effect: 7,
                },
                Hand::default(),
            ],
            ..Swing::default()
        }
    }

    /// prj_base's Arrow row: 60 m/s, swept against the level.
    const ARROW: Flight = Flight {
        initial: 60.0,
        acceleration: 0.0,
        min: 60.0,
        top: 60.0,
        simulation: false,
        mass: 0.0,
        static_collisions: true,
        dynamic_collisions: false,
        length: 0.0,
        width: 0.0,
    };

    /// A projectile launched by its first update (nothing moves on it) at `aim`.
    fn launched(at: Vec3, flight: &Flight, aim: Vec3) -> Flying {
        let mut flying = Flying::new(at);
        assert_eq!(
            flying.update(flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept")),
            (None, false)
        );
        assert_eq!(flying.at, at);
        flying
    }

    /// Fixture: a caster's personal space (apr_base `PerSpace`).
    const CASTER_SPACE: f32 = 0.4;

    /// The launch's way is the y axis of `GetLaunchRotation`'s quaternion (0x007E7F20), whose yaw passes through degrees
    /// (`ToAngle`'s factor at 0x00AF0E50, `FromYawPitchRoll`'s at 0x00AF14C0, not exact inverses): a launch along an axis
    /// is within this of it, per metre.
    const LAUNCH_SLACK: f32 = 1e-6;

    #[track_caller]
    fn assert_near(got: Vec3, wanted: Vec3, scale: f32) {
        assert!(
            got.distance(wanted) <= LAUNCH_SLACK * scale,
            "{got:?}, wanted {wanted:?}"
        );
    }

    /// The model is turned along its flight (0x007E95E0 to 0x007E95FA, `GetLaunchRotation` 0x007E7F20 at the launch): the
    /// rotation's Y axis is the heading, climbing as the way to the aim does; before the launch there is none.
    #[test]
    fn the_models_turn_points_its_y_axis_along_the_flight() {
        assert_eq!(Flying::new(Vec3::ZERO).rotation(), None);
        let aim = Vec3::new(-3.0, 4.0, 2.0);
        let arrow = launched(Vec3::ZERO, &ARROW, aim);
        let turn = arrow.rotation().expect("launched");
        assert_near(turn.y_axis(), arrow.heading(), 1.0);
        // Through degrees twice, at the launch and here.
        assert_near(turn.y_axis(), aim.normalized(), 2.0);
    }

    /// `GetModelRotation` (0x007E6D80) after the launch is `GetLaunchRotation`'s turn toward the aim (0x007E7F20), and Launch
    /// (0x007E80E0) takes the velocity from its Y axis (`GetYAxis` 0x004CBD30) times the initial speed.
    #[test]
    fn get_model_rotation_0x007e6d80_the_launch_turns_the_model_toward_the_aim() {
        let aim = Vec3::new(0.0, 6.0, 8.0);
        let arrow = launched(Vec3::ZERO, &ARROW, aim);
        let turn = arrow.rotation().expect("launched");
        assert_near(turn.y_axis(), Vec3::new(0.0, 0.6, 0.8), 1.0);
        assert_near(arrow.velocity, turn.y_axis() * ARROW.initial, ARROW.initial);
    }

    /// Each update that flies on turns the model along the velocity (0x007E95E0 to 0x007E95FA): with the aim moved, the next
    /// read answers the new way, not the launch's.
    #[test]
    fn get_model_rotation_0x007e6d80_follows_the_velocity_after_each_update() {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        assert_near(arrow.heading(), Vec3::new(1.0, 0.0, 0.0), 1.0);
        let aim = Vec3::new(0.0, 10.0, 0.0);
        let (stop, arrived) = arrow.update(&ARROW, 1.0 / 60.0, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        assert_eq!((stop, arrived), (None, false));
        assert_eq!(arrow.heading(), Vec3::new(0.0, 1.0, 0.0));
        assert_near(
            arrow.rotation().expect("launched").y_axis(),
            Vec3::new(0.0, 1.0, 0.0),
            2.0,
        );
    }

    /// The turn is `FromYawPitchRoll` with no roll (0x007E95FA, `GetLaunchRotation` 0x007E7F20): a climbing flight's X axis stays
    /// level, across the Y axis.
    #[test]
    fn get_model_rotation_0x007e6d80_has_no_roll() {
        let arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(3.0, 4.0, 5.0));
        let turn = arrow.rotation().expect("launched");
        assert!(turn.x_axis().z.abs() < LAUNCH_SLACK, "{:?}", turn.x_axis());
        assert!(turn.x_axis().dot(turn.y_axis()).abs() < LAUNCH_SLACK);
    }

    /// Before the launch nothing has turned the model (Launch 0x007E80E0 is the first `SetModelRotation`): no turn of the
    /// flight's, and no heading.
    #[test]
    fn get_model_rotation_0x007e6d80_before_the_launch_is_the_models_own() {
        let arrow = Flying::new(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((arrow.rotation(), arrow.heading()), (None, Vec3::ZERO));
    }

    /// `GetLaunchRotation` (0x007E7F20): the yaw is `ToAngle` of the unit way to the aim (0x007E7FA4), so the launch faces it
    /// across the ground.
    #[test]
    fn get_launch_rotation_0x007e7f20_yaws_toward_the_aim() {
        for flight in [ARROW, trap()] {
            let aim = Vec3::new(-6.0, 8.0, 0.0);
            let arrow = launched(Vec3::ZERO, &flight, aim);
            let got = arrow.heading().to_angle();
            assert!((got - aim.to_angle()).abs() < 1e-3, "{got} {}", aim.to_angle());
        }
    }

    /// A row without `Simulation` (+0x3A clear, 0x007E7F73) is pitched by the way's `Elevation` (0x007E7F7A): it leaves along
    /// the way to the aim, climbing with it.
    #[test]
    fn get_launch_rotation_0x007e7f20_a_straight_row_pitches_by_the_ways_elevation() {
        let arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(3.0, 0.0, 4.0));
        assert_near(arrow.heading(), Vec3::new(0.6, 0.0, 0.8), 2.0);
    }

    /// A `Simulation` row is pitched by `ComputeLaunchAngle` (0x007E7F86): a level aim is launched up its arc, the low one,
    /// or the high one with the wide flag.
    #[test]
    fn get_launch_rotation_0x007e7f20_a_simulation_row_pitches_by_its_arc() {
        let aim = Vec3::new(30.0, 0.0, 0.0);
        for wide in [false, true] {
            let mut arrow = Flying::new(Vec3::ZERO).with_wide_angle(wide);
            arrow.update(&trap(), 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            let want = launch_angle(30.0, 2.0, 30.0, 0.0, wide).unwrap();
            let got = arrow.heading().elevation();
            assert!(want > 1.0 && (got - want).abs() < 1e-2, "{wide}: {got} {want}");
        }
    }

    /// No roll (the 0 at 0x007E7F92): the launch turn's X axis is level, for a climbing arc too.
    #[test]
    fn get_launch_rotation_0x007e7f20_has_no_roll() {
        for flight in [ARROW, trap()] {
            let arrow = launched(Vec3::ZERO, &flight, Vec3::new(10.0, 10.0, 2.0));
            let turn = arrow.rotation().expect("launched");
            assert!(turn.x_axis().z.abs() < LAUNCH_SLACK, "{:?}", turn.x_axis());
        }
    }

    /// Straight above, the yaw is 0 and the launch goes up; on the projectile itself, `Normalized`'s (1, 0, 0) (0x007E7F56):
    /// level along +x.
    #[test]
    fn get_launch_rotation_0x007e7f20_above_is_up_and_on_itself_is_along_x() {
        let up = launched(Vec3::ZERO, &ARROW, Vec3::new(0.0, 0.0, 5.0));
        assert_near(up.heading(), Vec3::Z, 2.0);
        let at = Vec3::new(1.0, 2.0, 3.0);
        let still = launched(at, &ARROW, at);
        assert_near(still.heading(), Vec3::new(1.0, 0.0, 0.0), 2.0);
    }

    #[test]
    fn an_arrow_is_blocked_by_a_wall_but_a_miss_stays() {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        assert_near(arrow.velocity, Vec3::new(60.0, 0.0, 0.0), 60.0);
        arrow.flown = 2.0;
        let (stop, _) = arrow.update(
            &ARROW,
            5.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            CASTER_SPACE + ARROW_SWEEP_BEYOND_SPACE,
            1,
            2,
            &mut || 0,
            &mut |_, _, mask| {
                assert_eq!(mask, 0x1024);
                Some((Vec3::new(3.0, 0.0, 0.0), Struck::Wall { surface: Some(5) }))
            },
        );
        // A wall writes no object; its surface's sound row rides the stop (0x007E67F0 plays it there).
        assert_eq!((stop.unwrap().object, stop.unwrap().surface), (None, Some(5)));
        assert_eq!(arrow.at, Vec3::new(3.0, 0.0, 0.0));
        let mut hit = swing_of(1);
        block_arrow(&mut hit);
        assert_eq!(hit.hands[0].result, RESULT_BLOCKED);
        let mut miss = swing_of(RESULT_MISS);
        block_arrow(&mut miss);
        assert_eq!(miss.hands[0].result, RESULT_MISS);
        let mut none = swing_of(0);
        block_arrow(&mut none);
        assert_eq!(none.hands[0].result, 0);
    }

    #[test]
    fn the_caster_and_the_target_never_block_and_the_start_is_skipped() {
        for id in [1, 2] {
            let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
            arrow.flown = 5.0;
            let (stop, _) = arrow.update(
                &ARROW,
                1.0 / 60.0,
                Vec3::new(10.0, 0.0, 0.0),
                1.6,
                1,
                2,
                &mut || 0,
                &mut |_, _, _| Some((Vec3::new(5.0, 5.0, 5.0), Struck::Object(id))),
            );
            assert_eq!(stop, None);
            assert!((arrow.flown - 6.0).abs() < 1e-4);
        }
        // Another object blocks and is the one struck.
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        arrow.flown = 5.0;
        let (stop, _) = arrow.update(
            &ARROW,
            1.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            1.6,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| Some((Vec3::new(0.5, 0.5, 0.5), Struck::Object(9))),
        );
        assert_eq!((stop.unwrap().object, stop.unwrap().surface), (Some(9), None));
        // Under the skip nothing is swept at all (the ray is never asked), and the distance flown grows.
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(1.0, 0.0, 0.0));
        let (stop, arrived) = arrow.update(
            &ARROW,
            5.0 / 60.0,
            Vec3::new(1.0, 0.0, 0.0),
            1.6,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!((stop, arrived, arrow.flown), (None, true, 1.0));
        // A row without StaticCollisions is never swept.
        let spell = Flight {
            static_collisions: false,
            dynamic_collisions: false,
            ..ARROW
        };
        let mut bolt = launched(Vec3::ZERO, &spell, Vec3::new(10.0, 0.0, 0.0));
        bolt.flown = 5.0;
        let (stop, _) = bolt.update(
            &spell,
            1.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            1.6,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(stop, None);
    }

    /// `CProjectile::ScatterMissAim` (0x007E76D0): the offset starts at Z x dn (normalize(-dn x Z)), level and to the left of the
    /// shot, and turns about dn by +angle (about -dn by -angle, 0x007E77F1), so a quarter turn lifts it; an aim straight above
    /// starts it along +x (`Vector3::Normalized`'s (1, 0, 0) for a vertical dn, 0x007E773A).
    #[test]
    fn scatter_miss_aim_turns_its_offset_from_z_cross_the_aim() {
        /// Fixture: where the shot leaves from.
        const P: Vec3 = Vec3::new(0.0, 0.0, 0.0);
        /// Fixture: an aim 10 m along +x, where the offset is full size.
        const A: Vec3 = Vec3::new(10.0, 0.0, 0.0);
        /// Fixture: an aim 10 m straight above.
        const ABOVE: Vec3 = Vec3::new(0.0, 0.0, 10.0);
        /// Fixture: the rand() / 32767 that gives the full 1 m offset at 10 m.
        const FULL: f32 = 1.0;
        /// Fixture: rand() % 180 of no turn.
        const NO_TURN: f32 = 0.0;
        /// Fixture: rand() % 180 of a quarter turn.
        const QUARTER_TURN: f32 = 90.0;
        /// Fixture: how near 0 a component the turn leaves out comes, after the 1000 m stretch.
        const NEAR_ZERO: f32 = 1e-2;
        let Vec3 { x: _, y, z } = miss_destination(P, A, NO_TURN, FULL);
        assert!(y > 0.0 && z.abs() < NEAR_ZERO, "{y} {z}");
        let Vec3 { x: _, y, z } = miss_destination(P, A, QUARTER_TURN, FULL);
        assert!(z > 0.0 && y.abs() < NEAR_ZERO, "{y} {z}");
        let above = miss_destination(P, ABOVE, NO_TURN, FULL);
        assert!(above.x > 0.0 && above.y.abs() < NEAR_ZERO, "{above:?}");
    }

    /// A miss's scatter at the aim: where the line from the origin to `dest` crosses the plane through `a` (on +x) across the
    /// shot, which holds the scattered aim (the offset is at right angles to the shot), less `a`.
    fn passes_from(dest: Vec3, a: Vec3) -> f32 {
        (dest * (a.x / dest.x)).distance(a)
    }

    /// `ScatterMissAim` (0x007E76D0) draws the C runtime's rand() twice, the turn % 180 (0x007E77BA) and then the size / 32767
    /// (0x007E78B7), and no other stream.
    #[test]
    fn scatter_miss_aim_0x007e76d0_draws_the_crt_rand_twice_turn_then_size() {
        let (p, a) = (Vec3::new(0.0, 0.0, 1.0), Vec3::new(6.0, 3.0, 1.5));
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        let mut by_hand = crate::random::Randoms::default();
        let turn = (by_hand.crt_rand() % 180) as f32;
        let size = by_hand.crt_rand() as f32 / 32767.0;
        assert_eq!(dest, miss_destination(p, a, turn, size));
        assert_eq!(random.crt_rand(), by_hand.crt_rand());
        let mut fresh = crate::random::Randoms::default();
        assert_eq!((random.unit(), random.next_word()), (fresh.unit(), fresh.next_word()));
    }

    /// The offset's length is the size draw x min(|aim - p| / 10, 1), at least 0.2 m (0x007E785D to 0x007E78ED).
    #[test]
    fn scatter_miss_aim_0x007e76d0_scatters_by_the_size_up_to_10_m_and_at_least_0_2() {
        let p = Vec3::ZERO;
        // Sizes: full at 10 m, capped past it, in proportion nearer, and floored at 0.2 m.
        for (x, unit, want) in [
            (10.0, 1.0, 1.0),
            (40.0, 0.5, 0.5),
            (5.0, 1.0, 0.5),
            (2.0, 0.5, MISS_SCATTER_LEAST),
            (10.0, 0.0, MISS_SCATTER_LEAST),
        ] {
            let a = Vec3::new(x, 0.0, 0.0);
            let off = passes_from(miss_destination(p, a, 30.0, unit), a);
            assert!((off - want).abs() < 2e-3, "{x} m, {unit}: {off}");
        }
    }

    /// The model is turned along the way to the destination (`SetModelRotation` 0x007E79BC, FromYawPitchRoll of ToAngle and
    /// Elevation) and the launch takes its velocity from that turn: a ballistic row's miss leaves straight along the way, not on
    /// its arc.
    #[test]
    fn scatter_miss_aim_0x007e76d0_turns_the_model_and_the_launch_keeps_the_turn() {
        let (p, a) = (Vec3::new(0.0, 0.0, 1.0), Vec3::new(20.0, 5.0, 1.0));
        for flight in [ARROW, trap()] {
            let mut random = crate::random::Randoms::default();
            let mut arrow = Flying::new(p);
            let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&flight), a);
            let way = (dest - p).normalized();
            let turn = arrow.rotation().expect("turned by the scatter");
            assert_near(turn.y_axis(), way, 2.0);
            let (stop, ended) = arrow.update(&flight, 0.1, dest, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            assert_eq!((stop, ended, arrow.at), (None, false, p));
            assert_near(arrow.velocity, turn.y_axis() * flight.initial, flight.initial);
        }
    }

    /// `GetLaunchRotation` (0x007E7F20) has solved the arc toward the usual aim before the scatter: out of a ballistic row's
    /// reach, the arrow is marked for removal (0x007E6850) and never flies, the two draws made all the same; in reach, it
    /// flies although its 1000 m destination is past any arc.
    #[test]
    fn scatter_miss_aim_0x007e76d0_checks_the_arc_toward_the_usual_aim() {
        let p = Vec3::ZERO;
        let mut random = crate::random::Randoms::default();
        let mut far = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut far, Some(&trap()), Vec3::new(80.0, 0.0, 0.0));
        assert!(far.lost());
        let mut by_hand = crate::random::Randoms::default();
        by_hand.crt_rand();
        by_hand.crt_rand();
        assert_eq!(random.crt_rand(), by_hand.crt_rand());
        assert_eq!(
            far.update(&trap(), 0.1, dest, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None),
            (None, true)
        );
        assert_eq!(far.velocity, Vec3::ZERO);
        let mut near = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut near, Some(&trap()), Vec3::new(20.0, 0.0, 0.0));
        assert!(!near.lost());
        assert_eq!(
            near.update(&trap(), 0.1, dest, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None),
            (None, false)
        );
        assert!(near.speed() > 0.0);
    }

    /// The target the arrow ignores is cleared (+0x4C0 = -1, 0x007E79C1): flown at its destination with none, the arrow is
    /// stopped by its former target.
    #[test]
    fn scatter_miss_aim_0x007e76d0_clears_the_target_so_it_stops_the_arrow() {
        let (p, a) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        arrow.update(&ARROW, 0.1, dest, 0.0, 1, OBJECT_INVALID, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        let former = 2;
        let (stop, _) = arrow.update(&ARROW, 0.1, dest, 0.0, 1, OBJECT_INVALID, &mut || 0, &mut |_, _, _| {
            Some((Vec3::new(5.0, 0.0, 0.0), Struck::Object(former)))
        });
        assert_eq!(stop.map(|s| s.object), Some(Some(former)));
        assert!(!arrow_stopped_by(Struck::Object(former), 1, former));
    }

    /// `CProjectile::Update` (0x007E9630) ends a projectile only flown strictly over 1000 m (`TEST AH,0x41 / JNZ` at
    /// 0x007E9641), and `UpdateFlying` (0x007E9170) never tests the distance: the step that takes it over does not end the
    /// flight, and it is [`Flying::lost`] after it.
    #[test]
    fn update_0x007e9630_a_step_past_1000_m_does_not_end_the_flight() {
        let aim = Vec3::new(100.0, 0.0, 0.0);
        let mut arrow = launched(Vec3::ZERO, &ARROW, aim);
        arrow.flown = LONGEST_FLIGHT;
        assert!(!arrow.flown_too_far() && !arrow.lost(), "a tie is not over");
        arrow.flown = f32::NAN;
        assert!(!arrow.flown_too_far(), "nor is a NaN");
        arrow.flown = LONGEST_FLIGHT - 1.0;
        let (stop, arrived) = arrow.update(&ARROW, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
        assert_eq!((stop, arrived), (None, false));
        assert!(
            arrow.flown > LONGEST_FLIGHT && arrow.flown_too_far() && arrow.lost(),
            "{}",
            arrow.flown
        );
        assert!(!arrow.unreachable());
    }

    #[test]
    fn a_miss_flies_straight_past_the_target_and_is_removed_at_1000_m() {
        let p = Vec3::new(0.0, 0.0, 1.0);
        let a = Vec3::new(10.0, 0.0, 1.0);
        let dest = miss_destination(p, a, 90.0, 0.5);
        let length = dest.distance(p);
        assert!((length - 1000.0).abs() < 0.01);
        // At 10 m the offset is 0.5 m: the line passes the aim within 0.5 m but not through it.
        let along = (a.x - p.x) / (dest.x - p.x);
        let off = (p + (dest - p) * along).distance(a);
        assert!((off - 0.5).abs() < 0.01, "{off}");
        // It flies on to the fixed point with no wall in the way: never stopped, arrived only at that point, 1000 m out.
        let mut arrow = launched(p, &ARROW, dest);
        let mut stops = 0;
        let mut done = false;
        for _ in 0..40 {
            let (stop, arrived) = arrow.update(&ARROW, 1.0, dest, 1.6, 1, 2, &mut || 0, &mut |_, _, _| None);
            stops += usize::from(stop.is_some());
            if arrived {
                done = true;
                break;
            }
        }
        assert!(done && stops == 0 && arrow.flown >= 1000.0 - 0.01);
        // A wall behind the target stops it; the swing is not made BLOCKED by it (the host leaves a miss alone: result 3 stays).
        let mut arrow = launched(p, &ARROW, dest);
        arrow.flown = 5.0;
        let (stop, _) = arrow.update(&ARROW, 1.0, dest, 1.6, 1, 2, &mut || 0, &mut |_, _, _| {
            Some((Vec3::new(20.0, 0.0, 1.0), Struck::Wall { surface: Some(5) }))
        });
        assert!(stop.is_some());
        let mut miss = swing_of(RESULT_MISS);
        // block_arrow is not applied to a miss by the host; and if it were, a miss stays a miss.
        block_arrow(&mut miss);
        assert_eq!(miss.hands[0].result, RESULT_MISS);
    }

    #[test]
    fn a_straight_flight_homes_on_its_moving_aim_and_arrives_within_a_centimetre() {
        let mut bolt = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        // The aim moves each update: the velocity turns to it, its length the row's.
        bolt.update(
            &ARROW,
            0.01,
            Vec3::new(0.0, 10.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert!(bolt.at.x.abs() < 1e-6 && (bolt.at.y - 0.6).abs() < 1e-5);
        assert!((bolt.speed() - 60.0).abs() < 1e-3);
        // Within a step of the aim it is put there and has arrived.
        let (_, arrived) = bolt.update(
            &ARROW,
            1.0,
            Vec3::new(0.0, 10.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert!(arrived && bolt.at == Vec3::new(0.0, 10.0, 0.0));
    }

    /// A straight row at `speed` m/s, neither accelerating nor swept.
    fn straight_at(speed: f32) -> Flight {
        Flight {
            initial: speed,
            min: speed,
            top: speed,
            static_collisions: false,
            ..ARROW
        }
    }

    /// The first update of a projectile not yet launched (+0x440 clear) is `Launch` (0x007E918A): the velocity is the
    /// initial speed along the launch turn, nothing moves, nothing is swept and the flight goes on.
    #[test]
    fn update_flying_0x007e9170_launches_on_the_first_update_and_moves_nothing() {
        let mut arrow = Flying::new(Vec3::new(1.0, 2.0, 3.0));
        let got = arrow.update(
            &ARROW,
            0.5,
            Vec3::new(11.0, 2.0, 3.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(got, (None, false));
        assert_eq!((arrow.at, arrow.flown), (Vec3::new(1.0, 2.0, 3.0), 0.0));
        assert_near(arrow.velocity, Vec3::new(ARROW.initial, 0.0, 0.0), ARROW.initial);
    }

    /// A straight row's speed is |v| + Acceleration x dt, floored at MinSpeed, then cut to TopSpeed (0x007E9216 to
    /// 0x007E92E1), and the velocity is that speed along the way from the old position to the destination (0x007E92EF).
    #[test]
    fn update_flying_0x007e9170_a_straight_row_flies_its_stepped_speed_at_the_destination() {
        let flight = Flight {
            initial: 5.0,
            acceleration: 10.0,
            min: 15.0,
            top: 100.0,
            static_collisions: false,
            ..ARROW
        };
        let aim = Vec3::new(100.0, 0.0, 0.0);
        let mut bolt = launched(Vec3::ZERO, &flight, aim);
        bolt.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
        assert_eq!(bolt.velocity, Vec3::new(15.0, 0.0, 0.0));
        assert_eq!(bolt.at, Vec3::new(1.5, 0.0, 0.0));
        // Cut to the top, and the top taken even where the floor is above it.
        assert_eq!(flight.step(150.0, 0.1), 100.0);
        assert_eq!(
            Flight {
                min: 20.0,
                top: 10.0,
                ..flight
            }
            .step(0.0, 0.1),
            10.0
        );
    }

    /// The floor lifts the running speed once and the acceleration is added on top of it frame after frame (the speed is
    /// the velocity's length, kept from the last update: 0x007E91F6): InitialSpeed 5, MinSpeed 15, Acceleration 10 flies
    /// 15, 16, 17, not max(15, 5 + 10 t).
    #[test]
    fn update_flying_0x007e9170_the_floor_lifts_the_speed_once_and_the_acceleration_adds_to_it() {
        let flight = Flight {
            initial: 5.0,
            acceleration: 10.0,
            min: 15.0,
            top: 100.0,
            static_collisions: false,
            ..ARROW
        };
        let aim = Vec3::new(100.0, 0.0, 0.0);
        let mut bolt = launched(Vec3::ZERO, &flight, aim);
        for want in [15.0, 16.0, 17.0] {
            bolt.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            assert!((bolt.speed() - want).abs() < 1e-4, "{} {want}", bolt.speed());
        }
    }

    /// |v| + Acceleration x dt is summed by the float unit wide and rounded to a float once (0x007E923B to 0x007E924E): a
    /// product a float would round down onto half a unit of 1 leaves the sum over it, so it rounds up.
    #[test]
    fn update_flying_0x007e9170_the_speed_step_is_rounded_once() {
        let flight = Flight {
            acceleration: 1.0 + 2f32.powi(-9),
            min: 0.0,
            top: 10.0,
            ..ARROW
        };
        // Acceleration x dt is 2^-24 x (1 + 2^-27): a float's product is 2^-24, the tie that rounds 1 + 2^-24 to 1.
        let dt = (1.0 - 2f32.powi(-9) + 2f32.powi(-18)) * 2f32.powi(-24);
        assert_eq!(flight.step(1.0, dt), 1.0 + f32::EPSILON);
    }

    /// A ballistic row's velocity gains (0, 0, -9.81) x Mass x dt (0x007E9321 to 0x007E937E) and is not re-aimed: a
    /// destination moved aside leaves its level components as they were.
    #[test]
    fn update_flying_0x007e9170_a_ballistic_row_gains_the_fall_and_is_not_re_aimed() {
        let flight = trap();
        let mut shot = launched(Vec3::ZERO, &flight, Vec3::new(20.0, 0.0, 0.0));
        let before = shot.velocity;
        shot.update(
            &flight,
            0.1,
            Vec3::new(0.0, 20.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert_eq!(shot.velocity, before + GRAVITY * flight.mass * 0.1);
        assert_eq!((shot.velocity.x, shot.velocity.y), (before.x, before.y));
    }

    /// The step's end is the old position + v x dt, or the destination where that is strictly nearer than the step
    /// (0x007E93A6 to 0x007E9446), for a ballistic row too; a tie keeps the step's end. A ballistic row put on its
    /// destination flies on: no nearness ends it (the test at 0x007E954B is a straight row's alone).
    #[test]
    fn update_flying_0x007e9170_the_step_ends_on_a_nearer_destination_and_a_tie_keeps_it() {
        let weightless = Flight { mass: 0.0, ..trap() };
        let fly = |aim: Vec3| {
            let mut shot = launched(Vec3::ZERO, &trap(), Vec3::new(20.0, 0.0, 0.0));
            shot.velocity = Vec3::new(10.0, 0.0, 0.0);
            let got = shot.update(&weightless, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
            (got, shot.at)
        };
        assert_eq!(fly(Vec3::new(0.0, 0.5, 0.0)), ((None, false), Vec3::new(0.0, 0.5, 0.0)));
        assert_eq!(fly(Vec3::new(0.0, 1.0, 0.0)), ((None, false), Vec3::new(1.0, 0.0, 0.0)));
    }

    /// The distance flown (+0x468) gains the length from the old position to the new one wherever `SetPosition` put it, the
    /// stuck position of a stop included (0x007E94BF to 0x007E9516).
    #[test]
    fn update_flying_0x007e9170_a_stop_adds_the_way_to_where_it_sticks_to_the_distance_flown() {
        let (stop, arrow, _) = stopped_at(0.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), 0);
        assert_eq!(stop.stuck, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!((arrow.at, arrow.flown), (Vec3::new(3.0, 0.0, 0.0), 5.0));
    }

    /// A swept stop (0x007E946F) puts the projectile at the hit point moved on along the heading it had going into the step
    /// by `ComputeStuckPosition`'s depth (0x007E9488), and the stop turns the attack BLOCKED unless it is a miss (0x007E94AB).
    #[test]
    fn update_flying_0x007e9170_a_stop_sticks_along_the_heading_and_blocks_all_but_a_miss() {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let (stop, arrow, drawn) = stopped_at(2.0, aim, Vec3::new(3.0, 0.0, 0.0), 0);
        let heading = arrow.heading();
        assert_eq!(drawn, 1);
        assert_eq!(stop.point, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(stop.stuck, Vec3::new(3.0, 0.0, 0.0) + heading * stuck_depth(2.0, 0));
        assert_eq!(arrow.at, stop.stuck);
        let mut hit = swing_of(1);
        block_arrow(&mut hit);
        assert_eq!(hit.hands[0].result, RESULT_BLOCKED);
        let mut miss = swing_of(RESULT_MISS);
        block_arrow(&mut miss);
        assert_eq!(miss.hands[0].result, RESULT_MISS);
    }

    /// A move shorter than 1e-6 m ends the flight (0x007E9530 to 0x007E9546), where the destination is still far.
    #[test]
    fn update_flying_0x007e9170_a_step_under_a_micron_ends_the_flight() {
        let crawl = Flight {
            initial: SHORTEST_STEP,
            min: 0.0,
            top: SHORTEST_STEP,
            static_collisions: false,
            ..ARROW
        };
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut shot = launched(Vec3::ZERO, &crawl, aim);
        assert_eq!(
            shot.update(&crawl, 0.5, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept")),
            (None, true)
        );
        assert!(shot.at.x > 0.0);
    }

    /// A straight row ends within 0.01 m of its destination (0x007E954B to 0x007E95B2) without being put on it; 2 cm short
    /// flies on.
    #[test]
    fn update_flying_0x007e9170_a_straight_row_ends_within_a_centimetre_of_its_destination() {
        let flight = straight_at(10.0);
        for (aim_x, ends) in [(1.005, true), (1.02, false)] {
            let aim = Vec3::new(aim_x, 0.0, 0.0);
            let mut bolt = launched(Vec3::ZERO, &flight, aim);
            let got = bolt.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            assert_eq!(got, (None, ends), "{aim_x}");
            assert!(bolt.at.x < aim_x && aim.distance(bolt.at) > 0.0);
            assert_eq!(aim.distance(bolt.at) < ARRIVED_WITHIN, ends);
        }
    }

    /// Only a step that ends nothing turns the model along the velocity (0x007E95C8 to 0x007E9609); an arriving one goes to
    /// `Arrive` (0x007E961E) and leaves the heading it had.
    #[test]
    fn update_flying_0x007e9170_an_arriving_step_keeps_the_heading() {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        let before = arrow.heading();
        let aim = Vec3::new(0.0, 0.5, 0.0);
        let got = arrow.update(&ARROW, 0.1, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
        assert_eq!((got, arrow.at), ((None, true), aim));
        assert_eq!(arrow.heading(), before);
        assert!(arrow.velocity.y > 59.0, "{:?}", arrow.velocity);
    }

    fn trap() -> Flight {
        Flight {
            initial: 30.0,
            simulation: true,
            mass: 2.0,
            ..ARROW
        }
    }

    /// `CProjectile::ComputeLaunchAngle` (0x007E7CF0) marks a ballistic launch whose arc cannot reach the aim for removal
    /// (`MarkForRemoval` 0x007E6850): 80 m is past a 30 m/s, mass 2 arc's reach, so the flight ends at the launch with no
    /// stop and the projectile is lost, never moved.
    #[test]
    fn mark_for_removal_0x007e6850_an_unreachable_launch_is_lost() {
        let mut far = Flying::new(Vec3::ZERO);
        let ended = far.update(
            &trap(),
            0.1,
            Vec3::new(80.0, 0.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(ended, (None, true));
        assert!(far.lost());
        assert_eq!(far.at, Vec3::ZERO);
    }

    /// A hold node's world turn: a quarter turn about +x, so its y axis points up (+z) and its z axis along -y.
    fn hold_turn() -> Quat {
        Quat::from_axis_angle(Vec3::X, std::f32::consts::FRAC_PI_2)
    }

    /// The first update of `p` toward `aim`: the launch.
    fn launch(p: &mut Flying, flight: &Flight, aim: Vec3) -> (Option<ArrowStop>, bool) {
        p.update(flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"))
    }

    /// `Launch` (0x007E80E0) with an owner and a model: the model's own world turn (slot 0x38 at 0x007E81AB, set at
    /// 0x007E81D9), not `GetLaunchRotation`'s; the velocity is InitialSpeed x its y axis (0x007E82A6 to 0x007E82F3), away from
    /// an aim along +x.
    #[test]
    fn launch_0x007e80e0_a_held_projectile_leaves_along_its_models_turn() {
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        assert_eq!(launch(&mut arrow, &ARROW, Vec3::new(10.0, 0.0, 0.0)), (None, false));
        assert_near(arrow.velocity, Vec3::Z * ARROW.initial, ARROW.initial);
        assert_near(arrow.heading(), Vec3::Z, 1.0);
    }

    /// A held ballistic projectile solves no arc (no `ComputeLaunchAngle` on the held path, 0x007E8178 to 0x007E81DE): an aim
    /// past the arc's reach does not mark it for removal, and it leaves along its turn.
    #[test]
    fn launch_0x007e80e0_a_held_ballistic_projectile_is_not_lost_out_of_reach() {
        let mut far = Flying::new(Vec3::ZERO).held_in(hold_turn());
        assert_eq!(launch(&mut far, &trap(), Vec3::new(80.0, 0.0, 0.0)), (None, false));
        assert!(!far.lost() && !far.unreachable());
        assert_near(far.velocity, Vec3::Z * trap().initial, trap().initial);
    }

    /// With no owner (a script's: `GetObjectById` of -1 answers 0 at 0x007E816F), `GetLaunchRotation` (0x007E81FD): it leaves
    /// toward its aim at InitialSpeed.
    #[test]
    fn launch_0x007e80e0_without_an_owner_leaves_toward_the_aim() {
        let mut bolt = Flying::new(Vec3::ZERO);
        assert_eq!(launch(&mut bolt, &ARROW, Vec3::new(0.0, 3.0, 4.0)), (None, false));
        assert_near(
            bolt.velocity,
            Vec3::new(0.0, 0.6, 0.8) * ARROW.initial,
            2.0 * ARROW.initial,
        );
    }

    /// With no owner, a ballistic arc out of reach is found by `GetLaunchRotation` (ComputeLaunchAngle into MarkForRemoval
    /// 0x007E6850): lost at the launch, never flown.
    #[test]
    fn launch_0x007e80e0_without_an_owner_an_arc_out_of_reach_is_lost() {
        let mut far = Flying::new(Vec3::ZERO);
        assert_eq!(launch(&mut far, &trap(), Vec3::new(80.0, 0.0, 0.0)), (None, true));
        assert!(far.unreachable() && far.lost());
        assert_eq!(far.velocity, Vec3::ZERO);
    }

    /// The launch moves nothing (no step in 0x007E80E0): held or not, the projectile is where it was released.
    #[test]
    fn launch_0x007e80e0_moves_nothing() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        for mut p in [Flying::new(at), Flying::new(at).held_in(hold_turn())] {
            launch(&mut p, &ARROW, Vec3::new(20.0, 2.0, 3.0));
            assert_eq!((p.at, p.flown), (at, 0.0));
            assert!(p.launched());
        }
    }

    /// A miss's `ScatterMissAim` runs after the launch's own turn (0x007E822A): its turn is the one the velocity is taken
    /// from, for a held arrow too.
    #[test]
    fn launch_0x007e80e0_a_miss_scatter_turns_a_held_arrow_after_its_hold() {
        let (p, a) = (Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0));
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(p).held_in(hold_turn());
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        launch(&mut arrow, &ARROW, dest);
        assert_near(
            arrow.velocity,
            (dest - p).normalized() * ARROW.initial,
            4.0 * ARROW.initial,
        );
    }

    /// No `GetLaunchRotation` runs on the held path, so a miss's scatter toward an aim past a ballistic arc's reach does not
    /// mark a held arrow for removal (as it does an unheld one, 0x007E6850).
    #[test]
    fn launch_0x007e80e0_a_held_misss_scatter_solves_no_arc() {
        let a = Vec3::new(80.0, 0.0, 0.0);
        let mut random = crate::random::Randoms::default();
        let mut held = Flying::new(Vec3::ZERO).held_in(hold_turn());
        let dest = scatter_miss_aim(&mut random, &mut held, Some(&trap()), a);
        assert!(!held.lost());
        assert_eq!(launch(&mut held, &trap(), dest), (None, false));
        let mut loose = Flying::new(Vec3::ZERO);
        scatter_miss_aim(&mut random, &mut loose, Some(&trap()), a);
        assert!(loose.lost());
    }

    /// +0x440 set at the launch (0x007E83C7): the next update flies (UpdateFlying 0x007E918A), along the way to the aim
    /// for a straight row, held or not, and the velocity's speed is the launch's.
    #[test]
    fn launch_0x007e80e0_the_next_update_flies_and_does_not_launch_again() {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        launch(&mut arrow, &ARROW, aim);
        let (stop, arrived) = arrow.update(&ARROW, 1.0 / 60.0, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        assert_eq!((stop, arrived), (None, false));
        assert!(
            (arrow.at.x - 1.0).abs() < 1e-4 && arrow.at.y.abs() < 1e-4 && arrow.at.z.abs() < 1e-4,
            "{:?}",
            arrow.at
        );
        assert_eq!(arrow.heading(), Vec3::X);
    }

    /// The turn set at 0x007E81D9 is the held model's own quaternion, roll and all: `GetModelRotation` (0x007E6D80) answers
    /// it after the launch, not a yaw and pitch made from the heading, until an update that flies on turns the model along
    /// its velocity (0x007E95E0 to 0x007E95FA). Before the launch the flight has given the model no turn.
    #[test]
    fn launch_0x007e80e0_a_held_launch_keeps_the_models_own_turn_until_it_flies_on() {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        assert_eq!(arrow.rotation(), None);
        launch(&mut arrow, &ARROW, aim);
        assert_eq!(arrow.rotation(), Some(hold_turn()));
        arrow.update(&ARROW, 1.0 / 60.0, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        assert_eq!(
            arrow.rotation(),
            Some(Quat::from_yaw_pitch_roll(Vec3::X.to_angle(), Vec3::X.elevation(), 0.0))
        );
    }

    /// A miss's scatter sets the model's turn over the hold's (`SetModelRotation` 0x007E79BC, after 0x007E81D9): the turn
    /// after the launch is the scatter's, whose y axis is the way to the miss's destination.
    #[test]
    fn launch_0x007e80e0_a_scattered_held_arrow_has_the_scatters_turn() {
        let a = Vec3::new(20.0, 0.0, 0.0);
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        launch(&mut arrow, &ARROW, dest);
        let turn = arrow.rotation().expect("turned by the scatter");
        assert_ne!(turn, hold_turn());
        assert_near(turn.y_axis(), dest.normalized(), 4.0);
    }

    /// The held model's world place (slot 0x34 at 0x007E819D): the hold node's place plus the node's turn of (0, 0,
    /// ProjectileOffset), where `AttachToHoldNode` (0x007E6F70) put it in the node's frame; it leaves with the node's turn.
    #[test]
    fn launch_0x007e80e0_a_held_arrow_leaves_from_its_models_place_in_the_node() {
        let node = Vec3::new(1.0, 2.0, 3.0);
        let mut arrow = Flying::released_from(node, hold_turn(), 0.5);
        assert_near(arrow.at, Vec3::new(1.0, 1.5, 3.0), 4.0);
        let at = arrow.at;
        launch(&mut arrow, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(arrow.at, at);
        assert_near(arrow.heading(), Vec3::Z, 1.0);
        assert_eq!(Flying::released_from(node, hold_turn(), 0.0).at, node);
    }

    /// `CProjectile::MarkForRemoval` (0x007E6850) is called only for an arc that cannot reach: a launch 10 m away is not
    /// marked, its flight goes on and it is not lost.
    #[test]
    fn mark_for_removal_0x007e6850_a_reachable_launch_flies_on() {
        let mut near = Flying::new(Vec3::ZERO);
        let ended = near.update(
            &trap(),
            0.1,
            Vec3::new(10.0, 0.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(ended, (None, false));
        assert!(!near.lost());
    }

    /// An arrow of model length `length` launched from the origin toward `aim`, stopped by a wall at `point` on its next update
    /// with each `rand()` answering `roll`. Answers the stop, the arrow and how many rolls were drawn.
    fn stopped_at(length: f32, aim: Vec3, point: Vec3, roll: u32) -> (ArrowStop, Flying, u32) {
        let flight = Flight { length, ..ARROW };
        let mut arrow = launched(Vec3::ZERO, &flight, aim);
        arrow.flown = 2.0;
        let mut drawn = 0;
        let (stop, _) = arrow.update(
            &flight,
            5.0 / 60.0,
            aim,
            1.6,
            1,
            2,
            &mut || {
                drawn += 1;
                roll
            },
            &mut |_, _, _| Some((point, Struck::Wall { surface: None })),
        );
        (stop.expect("stopped"), arrow, drawn)
    }

    /// The stop of an arrow flown from the origin toward (10, 0, 0) whose ray meets a wall of `surface` at (3, 0, 0).
    fn wall_stop(surface: Option<i32>) -> ArrowStop {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        arrow.flown = 2.0;
        let (stop, _) = arrow.update(
            &ARROW,
            5.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            CASTER_SPACE + ARROW_SWEEP_BEYOND_SPACE,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| Some((Vec3::new(3.0, 0.0, 0.0), Struck::Wall { surface })),
        );
        stop.expect("stopped by the wall")
    }

    /// `CProjectile::PlaySurfaceHitSound` (0x007E67F0): a wall whose shape mask has 0x1000 (hit +0x24, 0x007E6825) plays
    /// nothing; the ray gives it no surface, and the arrow's stop carries none for the host to sound.
    #[test]
    fn play_surface_hit_sound_0x007e67f0_a_0x1000_shape_carries_no_surface() {
        let stop = wall_stop(None);
        assert_eq!(stop.surface, None);
        assert_eq!(stop.object, None);
    }

    /// `CProjectile::PlaySurfaceHitSound` (0x007E67F0): a wall's surface row (hit +0x28, 0x007E6827) is sounded at the hit
    /// point (the hit passed as the position, 0x007E682A): the stop carries both.
    #[test]
    fn play_surface_hit_sound_0x007e67f0_the_surface_rides_the_stop_at_the_hit_point() {
        let stop = wall_stop(Some(5));
        assert_eq!(stop.surface, Some(5));
        assert_eq!(stop.point, Vec3::new(3.0, 0.0, 0.0));
    }

    /// `CProjectile::ComputeStuckPosition` (0x007E6A80): the hit point plus the forward axis times the depth, on x, y and z.
    #[test]
    fn compute_stuck_position_is_the_hit_point_moved_along_the_forward_axis_by_the_depth() {
        let (stop, arrow, _) = stopped_at(2.0, Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.5, 3.0, -0.25), 0);
        assert_eq!(arrow.heading(), Vec3::new(0.0, 1.0, 0.0));
        // Depth 1.5 (0.75 of 2 m) along +y.
        assert_eq!(stop.point, Vec3::new(0.5, 3.0, -0.25));
        assert_eq!(stop.stuck, Vec3::new(0.5, 4.5, -0.25));
        assert_eq!(arrow.at, stop.stuck);
        // Along a slanted axis each component moves by its share.
        let (stop, arrow, _) = stopped_at(2.0, Vec3::new(3.0, 4.0, 0.0), Vec3::new(1.0, 1.0, 1.0), 0);
        let h = arrow.heading();
        for ((s, p), h) in stop
            .stuck
            .to_array()
            .iter()
            .zip(stop.point.to_array())
            .zip(h.to_array())
        {
            assert!((s - (p + h * 1.5)).abs() < 1e-6, "{:?}", stop.stuck);
        }
    }

    /// The axis is the model's orientation's Y (GetOrientation 0x00A5CD00, GetYAxis 0x004CBD30), not the way to the hit point.
    #[test]
    fn compute_stuck_position_follows_the_models_facing_not_the_hit_points_direction() {
        // Flying along +x, the hit point off to the side at +y: the arrow moves on along +x only.
        let (stop, arrow, _) = stopped_at(2.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 0.0), 0);
        assert_near(arrow.heading(), Vec3::new(1.0, 0.0, 0.0), 1.0);
        assert_near(stop.stuck, Vec3::new(4.5, 1.0, 0.0), 4.5);
    }

    /// At a roll of 0 the depth is 0.75 of the model's length (+0x46C): len - (0.25 x len + 0).
    #[test]
    fn compute_stuck_position_at_roll_0_sits_three_quarters_of_the_length_in() {
        assert_eq!(stuck_depth(2.0, 0), 1.5);
        assert_eq!(stuck_depth(0.9126, 0), 0.9126 - 0.9126 * 0.25);
        let (stop, _, _) = stopped_at(0.8, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), 0);
        assert_near(stop.stuck, Vec3::new(3.0 + stuck_depth(0.8, 0), 0.0, 0.0), 3.6);
    }

    /// depth = len - (0.25 x len + 0.25 x len x roll / 100): 0.0025 x len less per roll unit, 0.5025 x len at roll 99.
    #[test]
    fn compute_stuck_position_depth_falls_a_quarter_of_the_length_over_the_roll() {
        for roll in [1, 25, 50, 99] {
            let want = 2.0 - (0.5 + 0.5 * roll as f32 / 100.0);
            assert!((stuck_depth(2.0, roll) - want).abs() < 1e-6, "{roll}");
        }
        assert!((stuck_depth(2.0, 99) - 1.005).abs() < 1e-6);
        assert!((stuck_depth(0.9126, 99) - 0.9126 * 0.5025).abs() < 1e-6);
        assert_eq!(stuck_depth(2.0, 0), 1.5);
        for roll in 0..100 {
            let depth = stuck_depth(2.0, roll);
            assert!(depth > 1.0 && depth <= 1.5, "{roll}: {depth}");
            if roll > 0 {
                assert!(depth < stuck_depth(2.0, roll - 1), "deeper at the higher roll {roll}");
            }
        }
    }

    /// The part held back, 0.25 x (roll / 100) x length + 0.25 x length, is worked wide and rounded to a float once (`FSTP` at
    /// 0x007E6AD5); the length less it is rounded once more (0x007E6AE3). No step before the sum is rounded to a float.
    #[test]
    fn compute_stuck_position_rounds_the_held_back_part_once_and_then_the_difference() {
        // Length 1, roll 57: the part held back is 0.3925, which lies above the middle of two floats and goes to the upper.
        // 1 less that is exactly between two floats and goes to the even one, the float below 0.6075. With 0.57 rounded to
        // a float first, the sum is itself a tie that goes down, and the depth comes out 0.6075.
        let depth = stuck_depth(1.0, 57);
        assert_eq!(depth.to_bits(), 0.6075f32.to_bits() - 1);
        let (length, roll) = (1.0f32, 57.0f32);
        let each_step_rounded = length - (length * 0.25 + length * roll / 100.0 * 0.25);
        assert_ne!(depth, each_step_rounded);
        for length in [0.37f32, 0.9126, 1.0, 2.0] {
            let wide = f64::from(length);
            for roll in 0..100 {
                let held_back = (STUCK_SHARE * (f64::from(roll) / STUCK_ROLL_SCALE) * wide + STUCK_SHARE * wide) as f32;
                let want = (wide - f64::from(held_back)) as f32;
                assert_eq!(stuck_depth(length, roll), want, "{length} {roll}");
            }
        }
    }

    /// The roll is rand() % 100 (0x007E6A90-0x007E6A9B), drawn once per stop: 150 acts as 50.
    #[test]
    fn compute_stuck_position_draws_one_roll_and_takes_it_modulo_100() {
        assert_eq!(stuck_depth(2.0, 150), stuck_depth(2.0, 50));
        assert_eq!(stuck_depth(2.0, 100), stuck_depth(2.0, 0));
        assert_eq!(stuck_depth(2.0, 32767), stuck_depth(2.0, 67));
        let (stop, _, drawn) = stopped_at(2.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), 150);
        assert_eq!(drawn, 1);
        assert!((stop.stuck.x - (3.0 + 1.25)).abs() < 1e-6);
    }

    /// The axis is the model's rotation as `UpdateFlying` (0x007E9170) last set it, before the stopping step: a falling shot is
    /// moved on along the heading it flew the step in with, not along the velocity that gravity has bent during the step.
    #[test]
    fn compute_stuck_position_takes_the_heading_the_model_had_going_into_the_step() {
        let flight = Flight { length: 2.0, ..trap() };
        let aim = Vec3::new(30.0, 0.0, 0.0);
        let mut arrow = launched(Vec3::ZERO, &flight, aim);
        let clear = arrow.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
        assert_eq!(clear, (None, false));
        let before = arrow.heading();
        let (stop, _) = arrow.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| {
            Some((Vec3::new(5.0, 0.0, 1.0), Struck::Wall { surface: None }))
        });
        let stop = stop.expect("stopped");
        let bent = divided(arrow.velocity, arrow.speed());
        assert!(
            (bent.z - before.z).abs() > 1e-3,
            "gravity bent the step: {before:?} {bent:?}"
        );
        let want = Vec3::new(5.0, 0.0, 1.0) + before * 1.5;
        assert_eq!(stop.stuck, want);
    }

    /// A model of length 0 sits at the hit point itself, whatever the roll.
    #[test]
    fn compute_stuck_position_with_no_length_stays_at_the_hit_point() {
        for roll in [0, 37, 99] {
            assert_eq!(stuck_depth(0.0, roll), 0.0);
            let (stop, arrow, _) = stopped_at(0.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.5, 0.0), roll);
            assert_eq!(stop.stuck, stop.point);
            assert_eq!(arrow.at, Vec3::new(3.0, 0.5, 0.0));
        }
    }

    /// `ComputeLaunchAngle` (0x007E7CF0): 1e-6 m across or less (the float at 0x00B23A64, `JNZ` at 0x007E7D9A), or a
    /// distance not a number, answers 0 with no removal, before the discriminant: an aim above out of reach included, and
    /// a launch straight up is flown, not removed.
    #[test]
    fn compute_launch_angle_0x007e7cf0_within_1e_6_across_is_0_with_no_removal() {
        assert_eq!(launch_angle(30.0, 2.0, LAUNCH_MIN_HORIZONTAL, 500.0, false), Some(0.0));
        assert_eq!(launch_angle(30.0, 2.0, 0.0, 500.0, true), Some(0.0));
        assert_eq!(launch_angle(30.0, 2.0, f32::NAN, 5.0, true), Some(0.0));
        let past = launch_angle(30.0, 2.0, LAUNCH_MIN_HORIZONTAL * 2.0, 5.0, false).unwrap();
        assert!(past > 0.0, "{past}");
        let above = launched(Vec3::ZERO, &trap(), Vec3::new(0.0, 0.0, 500.0));
        assert!(!above.lost());
    }

    /// Where the compare of the two roots is unordered the minus root is answered under either flag (0x007E7E9F,
    /// `JNP` at 0x007E7EC1): with g x of 0 the plus root is a quarter turn and the minus 0/0, and neither flag answers
    /// the quarter turn.
    #[test]
    fn compute_launch_angle_0x007e7cf0_an_unordered_compare_answers_the_minus_root() {
        for wide in [false, true] {
            let angle = launch_angle(30.0, 0.0, 10.0, 0.0, wide).unwrap();
            assert!(angle.is_nan(), "{wide}: {angle}");
        }
    }

    /// The float unit's widths are kept. v^2 stays a double (0x007E7E29): a speed whose square is past a float's range
    /// still has both roots a quarter turn, where a float's infinite square less the infinite root would be no number.
    /// g x stays a double (0x007E7DBE): one under a float's range still divides the minus root's 0 to 0, the flat arc,
    /// where a float's 0 would make it 0/0; the wide arc is then the quarter turn.
    #[test]
    fn compute_launch_angle_0x007e7cf0_keeps_the_float_units_widths() {
        for wide in [false, true] {
            let fast = launch_angle(1e20, 2.0, 10.0, 0.0, wide).unwrap();
            assert!((fast - 90.0).abs() < 1e-3, "{wide}: {fast}");
        }
        assert_eq!(launch_angle(30.0, 1e-41, 2e-6, 0.0, false), Some(0.0));
        let lobbed = launch_angle(30.0, 1e-41, 2e-6, 0.0, true).unwrap();
        assert!((lobbed - 90.0).abs() < 1e-3, "{lobbed}");
    }

    /// A discriminant <= 0 or not a number (`JNZ` at 0x007E7E0C on the unordered compare too) marks the projectile for
    /// removal: none, and the launch ends the flight.
    #[test]
    fn compute_launch_angle_0x007e7cf0_no_arc_marks_the_projectile_for_removal() {
        assert_eq!(launch_angle(30.0, 2.0, 50.0, 0.0, false), None);
        assert_eq!(launch_angle(30.0, 2.0, 50.0, 0.0, true), None);
        // v^4 infinite less an infinite term: not a number.
        assert_eq!(launch_angle(f32::INFINITY, 2.0, 10.0, 5.0, false), None);
        let mut far = Flying::new(Vec3::ZERO);
        let ended = far.update(
            &trap(),
            0.1,
            Vec3::new(30.0, 40.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert_eq!(ended, (None, true));
        assert!(far.lost());
    }

    /// Without the wide flag (+0x4B9) the smaller root: the flat arc, under 45 degrees.
    #[test]
    fn compute_launch_angle_0x007e7cf0_takes_the_low_arc_unless_wide() {
        let low = launch_angle(30.0, 2.0, 30.0, 0.0, false).unwrap();
        let high = launch_angle(30.0, 2.0, 30.0, 0.0, true).unwrap();
        assert!(low < 45.0 && low < high, "{low} {high}");
    }

    /// With the wide flag the larger root, the lobbed arc over 45 degrees (`JNP` at 0x007E7EC1), for an aim above or
    /// below as for a level one.
    #[test]
    fn compute_launch_angle_0x007e7cf0_wide_takes_the_high_arc() {
        for rise in [0.0, 5.0, -5.0] {
            let low = launch_angle(30.0, 2.0, 30.0, rise, false).unwrap();
            let high = launch_angle(30.0, 2.0, 30.0, rise, true).unwrap();
            assert!(high > 45.0 && high > low, "{rise}: {low} {high}");
        }
    }

    /// The answer is the radians x the double at 0x00AF0E50 ([`LAUNCH_DEGREES`]), rounded to a float: 30 m/s, mass 2, a level
    /// aim 30 m off, half of asin(g x / v^2) and its complement.
    #[test]
    fn compute_launch_angle_0x007e7cf0_answers_degrees() {
        let g = 2.0 * -LAUNCH_GRAVITY;
        let low = 0.5 * (g * 30.0 / 900.0).asin();
        let high = std::f64::consts::FRAC_PI_2 - low;
        for (wide, radians) in [(false, low), (true, high)] {
            let want = radians * LAUNCH_DEGREES;
            let got = f64::from(launch_angle(30.0, 2.0, 30.0, 0.0, wide).unwrap());
            assert!((got - want).abs() < 1e-3, "{wide}: {got} {want}");
        }
    }

    /// The height is the destination's z less the projectile's (0x007E7D2A), the distance across x and y alone: a higher aim
    /// is a steeper low arc, one too high is none, and the launch pitches the model by the angle of the aim's own x, y and z.
    #[test]
    fn compute_launch_angle_0x007e7cf0_takes_the_height_apart_from_the_distance() {
        let level = launch_angle(30.0, 2.0, 20.0, 0.0, false).unwrap();
        let higher = launch_angle(30.0, 2.0, 20.0, 5.0, false).unwrap();
        assert!(higher > level, "{level} {higher}");
        assert_eq!(launch_angle(30.0, 2.0, 10.0, 60.0, false), None);
        let from = Vec3::new(1.0, 1.0, 2.0);
        let arrow = launched(from, &trap(), from + Vec3::new(12.0, 16.0, 3.0));
        let want = launch_angle(30.0, 2.0, 20.0, 3.0, false).unwrap();
        assert!(
            (arrow.heading().elevation() - want).abs() < 1e-2,
            "{:?} {want}",
            arrow.heading()
        );
    }

    /// A row of no mass is not guarded (0x007E7E31, 0x007E7E60): the discriminant is v^4, over 0, so there is no removal
    /// and no early 0, and the minus root's 0/0 is answered, whatever the aim's height.
    #[test]
    fn compute_launch_angle_0x007e7cf0_no_mass_divides_by_0() {
        for rise in [0.0, 5.0, -5.0] {
            let angle = launch_angle(30.0, 0.0, 10.0, rise, false);
            assert!(angle.is_some_and(f32::is_nan), "{rise}: {angle:?}");
        }
    }

    #[test]
    fn a_ballistic_flight_lands_on_its_aim_and_ends_there() {
        for (aim, wide) in [
            (Vec3::new(30.0, 0.0, 0.0), false),
            (Vec3::new(20.0, 20.0, 3.0), true),
            (Vec3::new(25.0, 0.0, -6.0), false),
        ] {
            let mut shot = Flying {
                wide_angle: wide,
                ..Flying::new(Vec3::ZERO)
            };
            assert_eq!(
                shot.update(&trap(), 0.0, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None),
                (None, false)
            );
            assert!((shot.speed() - 30.0).abs() < 1e-3);
            let (mut peak, mut ended) = (0.0f32, false);
            for _ in 0..4000 {
                let (stop, arrived) = shot.update(&trap(), 0.002, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
                assert_eq!(stop, None);
                peak = peak.max(shot.at.z);
                if arrived {
                    ended = true;
                    break;
                }
            }
            // Integrated by velocity (not exactly), the path ends clamped on the aim, within a step of the true arc.
            assert!(ended && !shot.lost());
            assert!(shot.at.distance(aim) < 1e-4, "{:?}", shot.at);
            assert!(peak > 0.0);
        }
    }

    /// A world with a creature of appearance `appearance` (the caster) and a placeable.
    fn caster_world(appearance: i32) -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let caster = world.add(ObjectType::Creature, "caster", "caster", area, Vec3::ZERO);
        world.get_mut(caster).unwrap().appearance = appearance;
        let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        (world, caster, door)
    }

    /// The caster's skip as `IsInsideCasterSpace` (0x007E6A10) answers it over [`Appearances`].
    fn skip_of(world: &mut World, caster: u32) -> f32 {
        let mut f = Functions::new(world);
        f.data = Some(&Appearances);
        arrow_sweep_skip(&f, caster)
    }

    /// Whether one update of an arrow under `flight` that has flown `flown`, 1 m a step toward 10 m off, asks the sweep.
    fn sweeps(flight: &Flight, flown: f32, skip: f32) -> bool {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut arrow = launched(Vec3::ZERO, flight, aim);
        arrow.flown = flown;
        let mut asked = false;
        arrow.update(flight, 1.0 / 60.0, aim, skip, 1, 2, &mut || 0, &mut |_, _, _| {
            asked = true;
            None
        });
        asked
    }

    /// A Simulation row (+0x3A non-zero, `JNZ` at 0x007E6A29) is never inside its caster's space: its first step is swept
    /// although a live creature caster's space plus 1.2 m is far over the distance flown.
    #[test]
    fn is_inside_caster_space_0x007e6a10_a_simulation_row_is_never_inside() {
        let (mut world, caster, _) = caster_world(7);
        let skip = skip_of(&mut world, caster);
        assert!(skip > 1.0);
        let simulation = Flight {
            simulation: true,
            mass: 1.0,
            ..ARROW
        };
        assert!(sweeps(&simulation, 0.0, skip));
        // The same caster's arrow on a row without the flag is inside there.
        assert!(!sweeps(&ARROW, 0.0, skip));
    }

    /// The caster id names no creature (`GetCreatureById` null, `JZ` at 0x007E6A3F): gone or a placeable, not inside, so the
    /// sweep runs from the first step.
    #[test]
    fn is_inside_caster_space_0x007e6a10_without_a_creature_caster_is_not_inside() {
        let (mut world, _, door) = caster_world(7);
        for id in [door, 999, OBJECT_INVALID] {
            let skip = skip_of(&mut world, id);
            assert_eq!(skip, 0.0, "{id}");
            assert!(sweeps(&ARROW, 0.0, skip), "{id}");
        }
    }

    /// Inside while the caster's `PerSpace` (slot 0x9C) plus 1.2 m (the double at 0xAFEBC0) is over the distance flown: the
    /// sweep is skipped just under it.
    #[test]
    fn is_inside_caster_space_0x007e6a10_is_inside_under_per_space_and_1_2() {
        let (mut world, caster, _) = caster_world(7);
        let skip = skip_of(&mut world, caster);
        assert_eq!(skip, 0.7 + ARROW_SWEEP_BEYOND_SPACE);
        assert!(!sweeps(&ARROW, 0.0, skip));
        assert!(!sweeps(&ARROW, skip - 0.01, skip));
        assert!(sweeps(&ARROW, skip + 0.01, skip));
    }

    /// A tie is outside (`FCOMPP`, `TEST AH, 0x41` / `JNZ` at 0x007E6A61 to 0x007E6A68): flown exactly the space plus 1.2 m,
    /// the sweep runs.
    #[test]
    fn is_inside_caster_space_0x007e6a10_a_tie_is_outside() {
        let (mut world, caster, _) = caster_world(1);
        let skip = skip_of(&mut world, caster);
        assert_eq!(skip, 0.35 + ARROW_SWEEP_BEYOND_SPACE);
        assert!(sweeps(&ARROW, skip, skip));
    }

    /// The caster's space is asked at each call (the virtual call at 0x007E6A4B): its appearance changed, the next skip is the
    /// new radius's.
    #[test]
    fn is_inside_caster_space_0x007e6a10_reads_the_space_at_each_call() {
        let (mut world, caster, _) = caster_world(1);
        let before = skip_of(&mut world, caster);
        world.get_mut(caster).unwrap().appearance = 7;
        let after = skip_of(&mut world, caster);
        assert_eq!(
            (before, after),
            (0.35 + ARROW_SWEEP_BEYOND_SPACE, 0.7 + ARROW_SWEEP_BEYOND_SPACE)
        );
        // Flown between the two: inside under the new space, not under the old.
        assert!(sweeps(&ARROW, 1.7, before));
        assert!(!sweeps(&ARROW, 1.7, after));
    }

    #[test]
    fn a_ballistic_flight_falls_by_its_mass_and_is_swept_from_its_first_step() {
        let aim = Vec3::new(30.0, 0.0, 0.0);
        let mut shot = launched(Vec3::ZERO, &trap(), aim);
        let v0 = shot.velocity;
        // The velocity gains Mass x (0, 0, -9.81) x dt each update, and nothing re-aims it.
        for _ in 0..5 {
            shot.update(&trap(), 0.1, aim, 1.6, 1, 2, &mut || 0, &mut |_, _, _| None);
        }
        assert!((shot.velocity.z - (v0.z - 9.81)).abs() < 1e-3);
        assert_eq!(shot.velocity.x, v0.x);
        // The sweep never skips: the first step is swept.
        let mut shot = launched(Vec3::ZERO, &trap(), aim);
        let mut asked = 0;
        let (stop, _) = shot.update(&trap(), 0.1, aim, 1.6, 1, 2, &mut || 0, &mut |_, _, _| {
            asked += 1;
            Some((Vec3::new(2.0, 0.0, -0.1), Struck::Wall { surface: None }))
        });
        assert!(stop.is_some() && asked == 1);
        // Out of range it is removed at the launch and never flies.
        let mut far = Flying::new(Vec3::ZERO);
        let (_, arrived) = far.update(
            &trap(),
            0.1,
            Vec3::new(80.0, 0.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert!(arrived && far.lost() && far.velocity == Vec3::ZERO);
    }

    #[test]
    fn a_ranged_run_cuts_float_2_only_within_the_band() {
        // Out of the band: no test, no cut. In it without sight: a metre cut, until it would reach the spaces.
        assert_eq!(ranged_run(false, false, 31.0, 0.75), (false, 31.0, false));
        assert_eq!(ranged_run(true, false, 31.0, 0.75), (false, 30.0, false));
        assert_eq!(ranged_run(true, true, 30.0, 0.75), (true, 30.0, false));
        assert_eq!(ranged_run(true, false, 1.6, 0.75), (false, 1.6, true));
    }

    #[test]
    fn pending_reads_back_the_results() {
        let (mut world, mut scripts, attacker, target) = fight(1, RESULT_MISS);
        let swing = pending(&mut world, &mut scripts, attacker, target).unwrap();
        // The hit keeps its effect under the effect's own id (0x0065DE40: +0x20), the miss none; both aimed at the command's
        // target.
        let kept_id = swing.hands[0].effect;
        assert!(kept_id > 0);
        assert_eq!((swing.hands[0].result, swing.hands[0].target), (1, target));
        assert_eq!(
            swing.hands[1],
            Hand {
                result: RESULT_MISS,
                target,
                effect: 0
            }
        );
        assert_eq!(swing.duration, Some(1.25));
        assert!(!swing.missed());
        // GetAttackImpactDamageEffect(attacker, kept_id) is the main hand's impact, 5 damage.
        let stack = crate::game::combat::tests::call(
            &mut world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(kept_id)],
        );
        let Value::Engine(Engine { kind: EFFECT, id }) = stack[0] else {
            panic!("{stack:?}")
        };
        let Some(EngineData::Effect(e)) = world.engine(id) else {
            panic!("no effect")
        };
        assert_eq!(e.floats, [5.0]);
        // Fetched, it is gone: a second impact for the same effect finds an empty one.
        let again = crate::game::combat::tests::call(
            &mut world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(kept_id)],
        );
        let Value::Engine(Engine { id, .. }) = again[0] else {
            panic!()
        };
        assert!(matches!(world.engine(id), Some(EngineData::Effect(e)) if *e == EffectData::default()));
        // An id not kept is an empty effect.
        let stack = crate::game::combat::tests::call(
            &mut world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(kept_id + 100)],
        );
        let Value::Engine(Engine { id, .. }) = stack[0] else {
            panic!()
        };
        assert!(matches!(world.engine(id), Some(EngineData::Effect(e)) if *e == EffectData::default()));
    }

    /// An impact effect of id `id`, told apart by its one float `mark`.
    fn kept_effect(id: i32, mark: f32) -> EffectData {
        EffectData {
            id,
            kind: 1,
            floats: vec![mark],
            ..EffectData::default()
        }
    }

    /// GetAttackImpactDamageEffect(attacker, id): the effect it hands the script.
    fn impact_effect(world: &mut World, attacker: u32, id: i32) -> EffectData {
        let stack = crate::game::combat::tests::call(
            world,
            attacker,
            GET_ATTACK_IMPACT_DAMAGE_EFFECT,
            &[Value::Object(attacker), Value::Int(id)],
        );
        let Value::Engine(Engine { kind: EFFECT, id }) = stack[0] else {
            panic!("{stack:?}")
        };
        let Some(EngineData::Effect(e)) = world.engine(id) else {
            panic!("no effect")
        };
        e.clone()
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0): the kept effect whose own id (+0x20) is the one asked for is found
    /// (0x007C3721, returned at 0x007C3743), and GetAttackImpactDamageEffect (0x007C3770) hands it over.
    #[test]
    fn find_impact_effect_0x007c36e0_finds_the_effect_of_the_id() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let e = kept_effect(7, 5.0);
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, e.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), e);
    }

    /// `ForScript_GetAttackImpactDamageEffect` (0x007C3770): the effect found is taken out of the kept list
    /// (`VectorRemoveValue` 0x004E9640, called at 0x007C3790), so a second ask for its id finds none.
    #[test]
    fn get_attack_impact_damage_effect_0x007c3770_takes_the_effect_out() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let e = kept_effect(7, 5.0);
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, e.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), e);
        assert!(world.get(attacker).unwrap().creature.attack.effects.is_empty());
        assert_eq!(impact_effect(&mut world, attacker, 7), EffectData::default());
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0): with no kept effect of the id the search runs out (0x007C3701) and
    /// finds none (0x007C375A), so the script gets an empty effect and the kept one stays.
    #[test]
    fn find_impact_effect_0x007c36e0_an_id_not_kept_finds_none() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let e = kept_effect(7, 5.0);
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, e.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 8), EffectData::default());
        assert_eq!(world.get(attacker).unwrap().creature.attack.effects, vec![(7, e)]);
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0): with no kept effects at all (the array null or empty, 0x007C36F5 and
    /// 0x007C3701) none is found.
    #[test]
    fn find_impact_effect_0x007c36e0_no_kept_effects_finds_none() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        assert_eq!(impact_effect(&mut world, attacker, 7), EffectData::default());
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0) walks up from index 0 (0x007C36EC, 0x007C3726) and stops at the first
    /// match: of two kept effects of one id the earlier is found, and the later, left kept, answers the next ask.
    #[test]
    fn find_impact_effect_0x007c36e0_finds_the_earliest_of_one_id() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let (first, second) = (kept_effect(7, 1.0), kept_effect(7, 2.0));
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, first.clone()), (7, second.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), first);
        assert_eq!(
            world.get(attacker).unwrap().creature.attack.effects,
            vec![(7, second.clone())]
        );
        assert_eq!(impact_effect(&mut world, attacker, 7), second);
        assert_eq!(impact_effect(&mut world, attacker, 7), EffectData::default());
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0) finds only the matching effect: the others around it stay kept and are
    /// each found by their own id.
    #[test]
    fn find_impact_effect_0x007c36e0_leaves_the_others_kept() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let (a, b, c) = (kept_effect(3, 1.0), kept_effect(7, 2.0), kept_effect(9, 3.0));
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(3, a.clone()), (7, b.clone()), (9, c.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), b);
        assert_eq!(
            world.get(attacker).unwrap().creature.attack.effects,
            vec![(3, a.clone()), (9, c.clone())]
        );
        assert_eq!(impact_effect(&mut world, attacker, 9), c);
        assert_eq!(impact_effect(&mut world, attacker, 3), a);
    }

    /// SetAttackResult(attacker, 1, main, result2, off): a hit with `main`, and `off` with `result2` (the null effect for none).
    fn set_attack_result(world: &mut World, attacker: u32, main: EffectData, result2: i32, off: Option<EffectData>) {
        let mut handle = |e: Option<EffectData>| {
            let id = e.map_or(0, |e| world.keep(EngineData::Effect(e)));
            Value::Engine(Engine { kind: EFFECT, id })
        };
        let (main, off) = (handle(Some(main)), handle(off));
        crate::game::combat::tests::call(
            world,
            attacker,
            SET_ATTACK_RESULT,
            &[Value::Object(attacker), Value::Int(1), main, Value::Int(result2), off],
        );
    }

    /// The ids of the attacker's kept impact effects, oldest first.
    fn kept_ids(world: &World, attacker: u32) -> Vec<i32> {
        world
            .get(attacker)
            .unwrap()
            .creature
            .attack
            .effects
            .iter()
            .map(|(id, _)| *id)
            .collect()
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840) puts the effect at the back of the kept list (0x007C3852 push_back),
    /// where GetAttackImpactDamageEffect finds it by its id.
    #[test]
    fn store_impact_effect_0x007c3840_keeps_it_at_the_back() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects =
            vec![(1, kept_effect(1, 1.0)), (2, kept_effect(2, 2.0))];
        let e = kept_effect(3, 3.0);
        set_attack_result(&mut world, attacker, e.clone(), RESULT_MISS, None);
        assert_eq!(kept_ids(&world, attacker), [1, 2, 3]);
        assert_eq!(impact_effect(&mut world, attacker, 3), e);
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840) drops nothing while the push leaves 5 or fewer (0x007C3866
    /// `CMP EAX, 5; JBE`).
    #[test]
    fn store_impact_effect_0x007c3840_keeps_up_to_five() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        for id in 1..=5 {
            set_attack_result(&mut world, attacker, kept_effect(id, 0.0), RESULT_MISS, None);
        }
        assert_eq!(kept_ids(&world, attacker), [1, 2, 3, 4, 5]);
        assert_eq!(KEPT_EFFECTS, 5);
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840): a push that leaves 6 removes the oldest, index 0 (0x007C38BB
    /// `RemoveAt(0)`): it is found no more, the five newest are.
    #[test]
    fn store_impact_effect_0x007c3840_a_sixth_drops_the_oldest() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        for id in 1..=6 {
            set_attack_result(&mut world, attacker, kept_effect(id, id as f32), RESULT_MISS, None);
        }
        assert_eq!(kept_ids(&world, attacker), [2, 3, 4, 5, 6]);
        assert_eq!(impact_effect(&mut world, attacker, 1), EffectData::default());
        assert_eq!(impact_effect(&mut world, attacker, 2), kept_effect(2, 2.0));
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840) drops at most the front one a store: the list stays the five stored
    /// last, in the order they were stored.
    #[test]
    fn store_impact_effect_0x007c3840_keeps_the_five_latest_in_order() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        for id in 1..=8 {
            set_attack_result(&mut world, attacker, kept_effect(id, 0.0), RESULT_MISS, None);
        }
        assert_eq!(kept_ids(&world, attacker), [4, 5, 6, 7, 8]);
    }

    /// SETATTACKRESULT (0x0065DE40) stores the main hand's effect (0x0065DFA0), then the off hand's, each through
    /// `CCCombatData::StoreImpactEffect` (0x007C3840): with 4 kept the off hand's store is the sixth and drops the oldest.
    #[test]
    fn store_impact_effect_0x007c3840_both_hands_store_main_first() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects =
            (1..=4).map(|id| (id, kept_effect(id, 0.0))).collect();
        set_attack_result(&mut world, attacker, kept_effect(5, 0.0), 1, Some(kept_effect(6, 0.0)));
        assert_eq!(kept_ids(&world, attacker), [2, 3, 4, 5, 6]);
    }

    #[test]
    fn pending_fails_without_a_result_or_a_living_target() {
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
        // A deathblow fails the swing (GetSwingResults false, 0x006A4100): the -2 a player sees is the clear the scripts'
        // CommandDeathBlow in front makes.
        let (mut world, mut scripts, attacker, target) = fight(RESULT_DEATHBLOW, 0);
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        world.set_dead_for_test(target, true);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, target),
            Err(TARGET_DESTROYED)
        );
        world.destroy(target);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, target),
            Err(TARGET_DESTROYED)
        );
    }

    #[test]
    fn impacts_queued_per_hand() {
        let (mut world, mut scripts, attacker, target) = fight(2, 1);
        let swing = pending(&mut world, &mut scripts, attacker, target).unwrap();
        world.now = 3.0;
        attack_impact(&mut world, attacker, target, &swing);
        let mut events = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            assert_eq!(to, attacker);
            events.push(q.event);
        }
        let ints: Vec<_> = events.iter().map(|e| (e.kind, e.ints.clone())).collect();
        let ids = swing.hands.map(|h| h.effect);
        assert_eq!(
            ints,
            [(ATTACK_IMPACT, vec![2, ids[0]]), (ATTACK_IMPACT, vec![1, ids[1]])]
        );
        assert!(
            events
                .iter()
                .all(|e| e.creator == attacker && e.target == target && e.objects == [attacker, target])
        );
    }

    /// A ranged attacker shoots from no nearer than both spaces and no farther than the weapon's range, on the ground.
    #[test]
    fn ranged_reach_is_a_band() {
        let (mut world, _, attacker, target) = fight(1, 0);
        let mut at = |x: f32, z: f32| {
            world.get_mut(target).unwrap().position = Vec3::new(x, 0.0, z);
            let f = Functions::new(&mut world);
            in_ranged_reach(&f, attacker, target, 45.0)
        };
        // 2 m out, high above or not; 45 m; 46 m; on top of it (both spaces 0.7 m).
        assert!(at(2.0, 0.0));
        assert!(at(45.0, 9.0), "height does not count");
        assert!(!at(46.0, 0.0));
        assert!(!at(0.5, 0.0));
    }

    /// A user 2.0 m out (both spaces 0.35): within striking reach (2.9), out of InMeleeReach (1.9).
    #[test]
    fn striking_reach_is_a_metre_wider() {
        let (mut world, _, attacker, target) = fight(1, 0);
        // The fight's target stands 2.0 m out.
        let f = crate::world::game::human_spaces(&mut world);
        assert!(in_striking_reach(&f, attacker, target));
        assert!(!crate::game::combat::melee_ring::in_melee_reach(
            &f,
            attacker,
            target,
            Vec2::new(2.0, 0.0)
        ));
        world.get_mut(target).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        assert!(!in_striking_reach(
            &crate::world::game::human_spaces(&mut world),
            attacker,
            target
        ));
    }

    /// apr_base row 9 a wolf: PerSpace 0.45 and MeleeRingOffset 0.4 (the other rows 0.35 and 0).
    struct Wolves;

    impl crate::world::game::Data for Wolves {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE_APPEARANCE, "PerSpace", 9) => Some(0.45),
                (TABLE_APPEARANCE, "PerSpace", _) => Some(0.35),
                (TABLE_APPEARANCE, "MeleeRingOffset", 9) => Some(0.4),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// InStrikingReach measures to the target's slot 29 point (`CCCreature::GetStrikePoint`, 0x006A4EA0): the centre of its nearest usable melee ring,
    /// a wolf's 0.24 m along its facing (0.6 of its `MeleeRingOffset` 0.4, `CreateMeleeRings` 0x006AC39E). Reach
    /// 0.35 + 0.45 + 1.2 + 1.0 = 3.0.
    #[test]
    fn striking_reach_is_to_the_rings_centre() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        world.get_mut(target).unwrap().position = Vec3::new(3.2, 0.0, 0.0);
        let mut reaches = |facing: f32| {
            world.get_mut(target).unwrap().set_facing(facing);
            let mut f = Functions::new(&mut world);
            f.data = Some(&Wolves);
            in_striking_reach(&f, attacker, target)
        };
        // Facing 90 degrees the centre is 0.24 toward the attacker (-x): 2.96 away; facing 270, 3.44.
        assert!(reaches(90.0));
        assert!(!reaches(270.0));
        // A disabled whole circle (360 degrees) is not used: the position, 3.2, is out.
        struct Closed;
        impl crate::world::game::Data for Closed {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, c: &str) -> Option<f32> {
                match column {
                    "MeleeRingDisabledEnd" => Some(360.0),
                    _ => Wolves.m2da_float(table, column, row, c),
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        world.get_mut(target).unwrap().set_facing(90.0);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Closed);
        assert!(!in_striking_reach(&f, attacker, target));
        // A target that is not a creature has a space of 0.0 (CCObject slot 39, 0x0083A430), and is always in reach.
        let area = f.world.get(attacker).unwrap().area;
        let door = f
            .world
            .add(ObjectType::Placeable, "d", "d", area, Vec3::new(9.0, 0.0, 0.0));
        assert!(in_striking_reach(&f, attacker, door));
        assert!((reach(&f, attacker, door) - 1.55).abs() < 1e-6);
    }

    /// The fight with its target's appearance `appearance` placed at `at`, the attacker at the origin, under [`Wolves`]'
    /// tables; whether the attacker is within striking reach, and the reach (both spaces + 1.2 + 1.0).
    fn striking_at(appearance: i32, at: Vec3) -> (bool, f32) {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = appearance;
        world.get_mut(target).unwrap().position = at;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        (
            in_striking_reach(&f, attacker, target),
            reach(&f, attacker, target) + STRIKING_EXTRA,
        )
    }

    /// A target that is not a creature (its type byte is not 6, 0x006A3DCE `JNZ 0x006a3e67`) is in striking reach
    /// however far it stands: an item, a trigger or a placeable 500 m off.
    #[test]
    fn striking_reach_a_non_creature_is_always_in_reach() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let far = Vec3::new(500.0, -300.0, 40.0);
        let others: Vec<u32> = [ObjectType::Item, ObjectType::Trigger, ObjectType::Placeable]
            .into_iter()
            .map(|kind| world.add(kind, "o", "o", area, far))
            .collect();
        let f = Functions::new(&mut world);
        for other in others {
            assert!(in_striking_reach(&f, attacker, other));
        }
    }

    /// A creature target is in reach at a ground distance of at most both spaces + 1.2 + 1.0 (0x006A3DE4, 0x006A3E45),
    /// out of it beyond (0x006A3E5C): 0.35 + 0.35 + 1.2 + 1.0 = 2.9 here.
    #[test]
    fn striking_reach_is_both_spaces_and_melee_reach_and_a_metre() {
        let (_, within) = striking_at(7, Vec3::new(1.0, 0.0, 0.0));
        assert!((within - (0.35 + 0.35 + MELEE_REACH + STRIKING_EXTRA)).abs() < 1e-6);
        assert!(striking_at(7, Vec3::new(2.8, 0.0, 0.0)).0);
        assert!(striking_at(7, Vec3::new(0.0, -2.85, 0.0)).0);
        assert!(!striking_at(7, Vec3::new(2.95, 0.0, 0.0)).0);
        assert!(!striking_at(7, Vec3::new(-2.1, 2.1, 0.0)).0, "2.97 m on the diagonal");
    }

    /// A distance equal to the reach is in reach: only reach < distance fails (`TEST AH, 0x5; JP` at 0x006A3E57). One
    /// float step farther is out.
    #[test]
    fn striking_reach_at_exactly_the_reach_is_in() {
        let (_, within) = striking_at(7, Vec3::new(1.0, 0.0, 0.0));
        assert!(striking_at(7, Vec3::new(within, 0.0, 0.0)).0);
        assert!(striking_at(7, Vec3::new(0.0, within, 0.0)).0);
        let beyond = f32::from_bits(within.to_bits() + 1);
        assert!(!striking_at(7, Vec3::new(beyond, 0.0, 0.0)).0);
    }

    /// Height does not count: z is multiplied out as 0 * 0 (0x006A3E26-0x006A3E2A). A target 2.8 m out on the ground is in
    /// reach 30 m above or below; one 3.0 m out is not, at the attacker's height or not.
    #[test]
    fn striking_reach_ignores_height() {
        assert!(striking_at(7, Vec3::new(2.8, 0.0, 30.0)).0);
        assert!(striking_at(7, Vec3::new(2.8, 0.0, -30.0)).0);
        assert!(!striking_at(7, Vec3::new(3.0, 0.0, 0.0)).0);
        assert!(!striking_at(7, Vec3::new(3.0, 0.0, -1.0)).0);
    }

    /// Both personal spaces widen the reach (`PersonalSpaces` 0x00695320 at 0x006A3DDF): a target whose `PerSpace` is 0.45
    /// is in reach at 2.95 m (0.35 + 0.45 + 2.2 = 3.0), one of 0.35 is not (2.9); no ring offset in these tables.
    #[test]
    fn striking_reach_counts_both_personal_spaces() {
        struct Wide;
        impl crate::world::game::Data for Wide {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, column, row) {
                    (TABLE_APPEARANCE, "PerSpace", 9) => Some(0.45),
                    (TABLE_APPEARANCE, "PerSpace", _) => Some(0.35),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().position = Vec3::new(2.95, 0.0, 0.0);
        let mut reaches = |appearance: i32| {
            world.get_mut(target).unwrap().appearance = appearance;
            let mut f = Functions::new(&mut world);
            f.data = Some(&Wide);
            in_striking_reach(&f, attacker, target)
        };
        assert!(reaches(9));
        assert!(!reaches(7));
        // The attacker's own space counts as the target's does.
        world.get_mut(target).unwrap().appearance = 7;
        world.get_mut(attacker).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wide);
        assert!(in_striking_reach(&f, attacker, target));
    }

    /// The distance is worked as the exe works it: the squared ground distance rounded to a float (0x006A3E2C), its root
    /// rounded to a float (0x006A3E39), compared with the reach (each sum a float, 0x006A3DF2, 0x006A3E4B). Points around
    /// the reach's circle, a float step either side, are judged as that formula judges them.
    #[test]
    fn striking_reach_rounds_the_distance_as_the_exe() {
        let (_, within) = striking_at(7, Vec3::new(1.0, 0.0, 0.0));
        let exe = |x: f32, y: f32| {
            let (dx, dy) = (f64::from(0.0 - x), f64::from(0.0 - y));
            let d = f64::from((dx * dx + dy * dy) as f32).sqrt() as f32;
            d <= within
        };
        for step in 0..360 {
            let angle = (step as f32).to_radians() * 0.25;
            let (x, y) = (within * angle.cos(), within * angle.sin());
            for (x, y) in [
                (x, y),
                (f32::from_bits(x.to_bits() + 1), y),
                (x, f32::from_bits(y.to_bits() + 1)),
                (f32::from_bits(x.to_bits().saturating_sub(1)), y),
            ] {
                assert_eq!(striking_at(7, Vec3::new(x, y, 0.0)).0, exe(x, y), "at ({x}, {y})");
            }
        }
    }

    /// A distance that is not a number is in reach: the compare is unordered, `TEST AH, 0x5` finds C0 and C2 both set and
    /// the `JP` at 0x006A3E5A is taken to the answer 1.
    #[test]
    fn striking_reach_a_distance_not_a_number_is_in() {
        assert!(striking_at(7, Vec3::new(f32::NAN, 0.0, 0.0)).0);
        assert!(striking_at(7, Vec3::new(0.0, f32::NAN, 0.0)).0);
    }

    /// `CCObject`'s slot 39 (`Stub::ReturnZeroFloat` 0x0083A430, `fldz`) answers 0.0 for an object of any kind but a
    /// creature, whatever appearance it carries: only `CCCreature::PersonalSpace` (0x006A21A0) reads apr_base. The sum
    /// `PersonalSpaces` (0x00695320) is then the attacker's space alone, where a creature target adds its own.
    #[test]
    fn a_non_creatures_personal_space_is_zero() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let area = world.get(attacker).unwrap().area;
        let others: Vec<u32> = [
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Placeable,
            ObjectType::Waypoint,
        ]
        .into_iter()
        .map(|kind| {
            let o = world.add(kind, "o", "o", area, Vec3::new(1.0, 0.0, 0.0));
            world.get_mut(o).unwrap().appearance = 9;
            o
        })
        .collect();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        for o in others {
            assert_eq!(ranged_spaces(&f, attacker, o), 0.35);
        }
        assert!((ranged_spaces(&f, attacker, target) - 0.8).abs() < 1e-6);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): the sum of both objects' slot 39 (0x00695336, 0x00695351, the FADD at
    /// 0x00695353): two creatures give the sum of their apr_base `PerSpace`, whichever is first.
    #[test]
    fn personal_spaces_0x00695320_sums_both_creatures_spaces() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert!((ranged_spaces(&f, attacker, target) - 0.8).abs() < 1e-6);
        assert!((ranged_spaces(&f, target, attacker) - 0.8).abs() < 1e-6);
        assert!((reach(&f, attacker, target) - (0.8 + MELEE_REACH)).abs() < 1e-6);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): an object that is not a creature answers its slot 39 with
    /// `Stub::ReturnZeroFloat` (0x0083A430), so a placeable target adds nothing to the attacker's space.
    #[test]
    fn personal_spaces_0x00695320_a_non_creature_counts_zero() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(chest).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, attacker, chest), 0.35);
        assert!((reach(&f, attacker, chest) - (0.35 + MELEE_REACH)).abs() < 1e-6);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): a first object gone (0x0069532C JZ past its call) adds nothing, the sum the
    /// second's space alone.
    #[test]
    fn personal_spaces_0x00695320_a_missing_first_adds_nothing() {
        let (mut world, _, _, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, OBJECT_INVALID, target), 0.45);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): a second object gone (0x00695347 JZ past its call) adds nothing, the sum the
    /// first's space alone; both gone, the 0.0 seed (FLDZ 0x00695321).
    #[test]
    fn personal_spaces_0x00695320_a_missing_second_adds_nothing() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, attacker, OBJECT_INVALID), 0.35);
        assert_eq!(ranged_spaces(&f, OBJECT_INVALID, OBJECT_INVALID), 0.0);
    }

    /// `CCObject::PersonalSpaces` (0x00695320) asks its first object as it asks the second (0x00695336, 0x00695351): a
    /// placeable first adds 0.0 (0x0083A430) whatever its appearance, the sum the same with the two swapped. The melee
    /// reach and the ranged reach built on it (`InMeleeReach` 0x006A3D00, `InStrikingReach` 0x006A3DC0) count it so too.
    #[test]
    fn personal_spaces_0x00695320_asks_the_first_as_the_second() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let area = world.get(attacker).unwrap().area;
        let lever = world.add(ObjectType::Placeable, "l", "l", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(lever).unwrap().appearance = 9;
        let target_at = world.get(target).unwrap().position;
        world.get_mut(lever).unwrap().position = Vec3::new(target_at.x + 0.6, target_at.y, target_at.z);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, lever, target), 0.45);
        assert_eq!(ranged_spaces(&f, target, lever), 0.45);
        assert_eq!(ranged_spaces(&f, lever, lever), 0.0);
        assert!((reach(&f, lever, target) - (0.45 + MELEE_REACH)).abs() < 1e-6);
        // 0.6 m apart: beyond the target's space alone (0.45), in reach whichever is first; the placeable's row would
        // have made the least distance 0.9.
        assert!(in_ranged_reach(&f, lever, target, 10.0));
        assert!(in_ranged_reach(&f, target, lever, 10.0));
    }

    /// Slot 39 of a non-creature (0x0083A430: `fldz; ret`) reads and writes no memory: the object asked is as it was, and
    /// asking twice answers the same.
    #[test]
    fn a_non_creatures_personal_space_changes_nothing() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let door = world.add(ObjectType::Placeable, "d", "d", area, Vec3::new(1.0, 0.0, 0.0));
        let before = format!("{:?}", world.get(door).unwrap());
        let f = Functions::new(&mut world);
        let first = ranged_spaces(&f, attacker, door);
        assert_eq!(ranged_spaces(&f, attacker, door), first);
        assert_eq!(format!("{:?}", f.world.get(door).unwrap()), before);
    }

    /// The swing's first-run failures (0x007A87C0) answer -1 at once, before the scripts run: a dead attacker, a target
    /// out of striking reach (0x007A88A9), more than 60 degrees of elevation (0x007A88FE), no line of sight (0x007A8913); a dead
    /// target is -7 first (0x007A8899; one gone, 0x007A888A, the same). After the scripts, hands that both read 0 fail
    /// `GetSwingResults` (0x007A8963 not taken): -1.
    #[test]
    fn the_swings_first_run_fails_at_once() {
        struct Sight(bool);
        impl crate::world::game::Data for Sight {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn line_of_sight(&self, _: Vec3, _: Vec3) -> Option<bool> {
                Some(self.0)
            }
            // The swing's first run asks the attack's own sight test at a creature (0x0067C750).
            fn attack_line_of_sight(&self, _: Vec3, _: Vec3, _: u32, _: Vec3, _: u32) -> Option<bool> {
                Some(self.0)
            }
        }
        let run = |world: &mut World, scripts: &mut Table, sight: bool, attacker, target| {
            let mut f = Functions::new(world);
            f.scripts = Some(scripts);
            let data = Sight(sight);
            f.data = Some(&data);
            attack_pending(&mut f, attacker, target, false)
        };
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        assert!(run(&mut world, &mut scripts, true, attacker, target).is_ok());
        assert_eq!(run(&mut world, &mut scripts, false, attacker, target), Err(FAILED));
        world.get_mut(target).unwrap().position = Vec3::new(2.0, 0.0, 10.0);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
        world.get_mut(target).unwrap().position = Vec3::new(2.0, 0.0, 1.0);
        assert!(run(&mut world, &mut scripts, true, attacker, target).is_ok());
        world.get_mut(target).unwrap().position = Vec3::new(30.0, 0.0, 0.0);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
        world.set_dead_for_test(target, true);
        assert_eq!(
            run(&mut world, &mut scripts, true, attacker, target),
            Err(TARGET_DESTROYED)
        );
        world.set_dead_for_test(target, false);
        world.set_dead_for_test(attacker, true);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        assert_eq!(run(&mut world, &mut scripts, true, attacker, target), Err(FAILED));
    }

    /// The swing's lunge is only at a creature (0x007A8AA7) that is not itself lunging at this attacker: a target with no
    /// combat block (0x007A8AB4) or another attack target (0x007A8AC7) is lunged at, one lunging at the attacker
    /// (0x007A8AD2) is not; within 0.25 m of the place (0x007A8B44) there is none. The swing's own tests before it are its
    /// attacker's on every run (0x007A8867's wait comes after them, `swing_run_failure`); the attacker's second cast
    /// (0x007A892C) is the first's, the clip row is the table's pick (0x007A8A2D) and a swing of no time (0x007A8A88) has no
    /// lunge: the host's play.
    #[test]
    fn the_lunge_spares_a_target_lunging_back() {
        let open = |_: Vec2| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        world.get_mut(target).unwrap().creature.attack_target = Some(attacker);
        world.get_mut(target).unwrap().creature.lunging = true;
        assert_eq!(
            swing_lunge(&mut Functions::new(&mut world), attacker, target, &open),
            Ok(None)
        );
        world.get_mut(target).unwrap().creature.attack_target = None;
        assert!(
            swing_lunge(&mut Functions::new(&mut world), attacker, target, &open)
                .unwrap()
                .is_some()
        );
        let area = world.get(attacker).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(
            swing_lunge(&mut Functions::new(&mut world), attacker, chest, &open),
            Ok(None)
        );
    }

    /// The swing's elevation is of the target's position, not of its striking point (0x007A88AF): signed by the
    /// height, compared by its size.
    #[test]
    fn the_swings_elevation_is_position_to_position() {
        assert!((elevation(Vec3::ZERO, Vec3::new(1.0, 0.0, 1.0)) - 45.0).abs() < 1e-4);
        assert!((elevation(Vec3::ZERO, Vec3::new(1.0, 0.0, -1.0)) + 45.0).abs() < 1e-4);
        assert!((elevation(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 2.0)) - 90.0).abs() < 1e-4);
    }

    /// The attack's sight ray starts 0.35 m to a bow's right only with its weapons drawn (0x007C34C0 on the combat
    /// block), and the right is horizontal and of unit length whatever the target's height (0x0067C7B7-0x0067C827).
    #[test]
    fn the_sight_offset_needs_drawn_weapons_and_is_horizontal() {
        struct Bow;
        impl crate::world::game::Data for Bow {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == 6 && column == "Type" && row == 9).then_some(6)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().position = Vec3::new(3.0, 0.0, 4.0);
        let bow = world.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(bow).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 9,
            stack: 1,
            ..Default::default()
        }));
        world
            .get_mut(attacker)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
        let start = |world: &mut World| {
            let mut f = Functions::new(world);
            f.data = Some(&Bow);
            attack_sight_ray(&f, attacker, target).unwrap().from
        };
        let sheathed = start(&mut world);
        assert_eq!([sheathed.x, sheathed.y], [0.0, 0.0]);
        crate::world::creature::set_weapons_drawn(
            world.get_mut(attacker).unwrap(),
            true,
            crate::world::creature::DrawnHand::Both,
        );
        let drawn = start(&mut world);
        // Along +x the right is -y, a whole 0.35 m though the target is 4 m up.
        assert!(drawn.x.abs() < 1e-6 && (drawn.y + 0.35).abs() < 1e-6, "{drawn:?}");
    }

    #[test]
    fn reach_from_personal_spaces() {
        let (mut world, _, attacker, target) = fight(1, 0);
        let mut f = Functions::new(&mut world);
        // No tables: both the loader's default, 0.6 (0x00748A40).
        assert!((reach(&f, attacker, target) - 2.4).abs() < 1e-6);
        f.data = Some(&Appearances);
        // A human against a giant spider: 0.35 + 0.7 + 1.2.
        assert!((reach(&f, attacker, target) - 2.25).abs() < 1e-6);
    }

    /// Without a sight the stop distance is cut by a metre an update, down to both spaces, and then given up.
    #[test]
    fn a_ranged_walk_without_sight_cuts_its_stop_distance_then_gives_up() {
        // 30 m of range, spaces 0.7: 29 cuts of 1 m (29, 28, ... 1.7), the next would reach 0.7.
        let (mut stop, mut cuts) = (30.0, 0);
        while let Some(cut) = sight_cut(stop, 0.7) {
            stop -= cut;
            cuts += 1;
        }
        assert_eq!(cuts, 29);
        assert!(stop - 1.0 <= 0.7);
        let (mut world, _, attacker, target) = fight(1, 0);
        let f = crate::world::game::human_spaces(&mut world);
        assert!((ranged_spaces(&f, attacker, target) - 0.7).abs() < 1e-6);
    }

    #[test]
    fn a_humanoids_swing_lasts_the_scripts_time_and_the_clip_is_fitted_to_it() {
        // Alistair: a clip of 2.4 s fitted to 1.9 s: the speed takes the fade's fifth off the clip.
        // The times are whole milliseconds (0x00659D30's trunc): 1.5 s and 2.5 s are exact.
        let t = swing_timing(Some(1.5), Some(2.5), 1.5);
        assert!((t.seconds - 1.5).abs() < 1e-6 && (t.fade.unwrap() - 0.3).abs() < 1e-6);
        assert!((t.speed - (2.5 - 0.3) / 1.5).abs() < 1e-6);
        // BlendLength (0x00694FE0) truncates the fifth: 1999 ms gives 399, not 399.8.
        assert_eq!(blend_length_ms(1999), 399);
    }

    /// Without the scripts' time the swing is the clip less its fade of a fifth (0x006A41A0); a time set is taken whatever the
    /// creature is (the gate is the time's value alone).
    #[test]
    fn a_swing_without_the_scripts_time_is_the_clips_less_a_fifth() {
        let t = swing_timing(None, Some(2.0), 1.5);
        assert!((t.seconds - 1.6).abs() < 1e-6 && t.speed == 1.0 && (t.fade.unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(swing_timing(Some(1.0), Some(2.0), 1.5).seconds, 1.0);
        // No clip at all: the time asked for, else the fallback, and no fade.
        assert_eq!(swing_timing(Some(1.0), None, 1.5).seconds, 1.0);
        assert_eq!(swing_timing(None, None, 1.5).seconds, 1.5);
        assert_eq!(swing_timing(Some(0.0), None, 1.5).seconds, 1.5);
        assert_eq!(swing_timing(None, None, 1.5).fade, None);
    }

    /// 0x006A41A0 without the scripts' time (0x006A41F2 / 0x006A41FE): speed 1.0, the fade BlendLength(L, -2.0) and the
    /// swing L less that fade.
    #[test]
    fn a_swing_without_a_duration_plays_at_speed_one_for_the_clip_less_its_fifth() {
        let t = swing_timing(None, Some(2.5), SWING_SECONDS);
        assert_eq!(t.speed, 1.0);
        assert!((t.fade.unwrap() - 0.5).abs() < 1e-6, "{t:?}");
        assert!((t.seconds - 2.0).abs() < 1e-6, "{t:?}");
    }

    /// 0x006A41A0 with the scripts' time D above 0: the fade is BlendLength(D), the speed (L - BlendLength(D)) / D, and the
    /// swing lasts D whatever the clip's length, a clip shorter than D slowed to fit.
    #[test]
    fn a_swing_with_a_duration_lasts_it_and_fits_the_clip_to_it() {
        let t = swing_timing(Some(1.5), Some(0.5), SWING_SECONDS);
        assert!((t.seconds - 1.5).abs() < 1e-6, "{t:?}");
        assert!((t.fade.unwrap() - 0.3).abs() < 1e-6, "{t:?}");
        assert!((t.speed - 200.0 / 1500.0).abs() < 1e-6, "{t:?}");
        let long = swing_timing(Some(1.5), Some(4.0), SWING_SECONDS);
        assert!((long.seconds - 1.5).abs() < 1e-6, "{long:?}");
        assert!((long.speed - 3700.0 / 1500.0).abs() < 1e-6, "{long:?}");
    }

    /// The gate is the duration's value alone (0x006A41FE `JLE`): 0 or below is no duration, the clip's own timing.
    #[test]
    fn a_duration_not_above_zero_is_no_duration() {
        let none = swing_timing(None, Some(2.0), SWING_SECONDS);
        assert_eq!(swing_timing(Some(0.0), Some(2.0), SWING_SECONDS), none);
        assert_eq!(swing_timing(Some(-1.0), Some(2.0), SWING_SECONDS), none);
        // A thousandth is a whole millisecond above 0: taken.
        let d = swing_timing(Some(0.001), Some(2.0), SWING_SECONDS);
        assert!((d.seconds - 0.001).abs() < 1e-6, "{d:?}");
    }

    /// The fade is handed over as the rate 1000.0 over its milliseconds (0x006A423E), so it lasts exactly the blend's
    /// milliseconds; a clip of 4 ms has a blend of 0 ms, an instant fade.
    #[test]
    fn a_swings_fade_lasts_the_blends_milliseconds() {
        let t = swing_timing(None, Some(1.0), SWING_SECONDS);
        assert!(
            (t.fade.unwrap() - blend_length_ms(1000) as f32 / 1000.0).abs() < 1e-6,
            "{t:?}"
        );
        let tiny = swing_timing(None, Some(0.004), SWING_SECONDS);
        assert_eq!(blend_length_ms(4), 0);
        assert_eq!(tiny.fade, Some(0.0));
        assert!((tiny.seconds - 0.004).abs() < 1e-6, "{tiny:?}");
    }

    /// The times are whole milliseconds and the fifth truncates toward 0 (0x00694FE0): a 1999 ms clip fades 399 ms and lasts
    /// 1600 ms, as a 2000 ms clip does (400 and 1600).
    #[test]
    fn a_swings_fifth_truncates_in_whole_milliseconds() {
        assert_eq!(blend_length_ms(1999), 399);
        assert_eq!(blend_length_ms(2000), 400);
        let odd = swing_timing(None, Some(1.9995), SWING_SECONDS);
        assert!((odd.fade.unwrap() - 0.399).abs() < 1e-6, "{odd:?}");
        assert!((odd.seconds - 1.6).abs() < 1e-6, "{odd:?}");
        let even = swing_timing(None, Some(2.0), SWING_SECONDS);
        assert!((even.seconds - 1.6).abs() < 1e-6, "{even:?}");
    }

    /// The deathblow's attacker takes the nearest of the large creature's sync spots within 1.5 m, and a spot table with no row (or
    /// a Percentage of 0) ends the search whatever the later tables hold (`FindDeathblowSyncPlacement` 0x006A3780).
    #[test]
    fn the_nearest_spot_within_one_and_a_half_metres_is_chosen_and_a_missing_row_ends_the_search() {
        let row = |distance| {
            Some(SyncRow {
                percentage: 0.1,
                distance,
                angle_targ: 0.0,
            })
        };
        let at = |rows, radius| {
            deathblow_position(
                Vec3::new(0.0, 2.0, 0.0),
                radius,
                Vec3::ZERO,
                Vec3::new(0.0, 1.0, 0.0),
                rows,
            )
        };
        let none = Some(SyncRow {
            percentage: 0.0,
            distance: 2.0,
            angle_targ: 0.0,
        });
        // Spots 1.0, 1.8 and 2.2 m out: the attacker at 2.0 is nearest the second, and keeps it against the third's tie.
        assert_eq!(at([row(1.0), row(1.8), row(2.2), None, None], 0.1), 2);
        // A spot within the attacker's own radius is taken at once.
        assert_eq!(at([row(1.0), row(1.99), row(2.0), None, None], 0.3), 2);
        // Too far for all: none.
        assert_eq!(at([row(0.1), row(0.2), None, None, None], 0.3), 0);
        // The search stops at the first table with no row, or no Percentage, though the fourth would fit.
        assert_eq!(at([row(0.1), None, row(2.0), row(2.0), row(2.0)], 0.3), 0);
        assert_eq!(at([row(1.0), none, row(2.0), row(2.0), row(2.0)], 0.3), 1);
    }

    /// A sync row of Percentage 1 whose spot is `distance` along the target's orientation turned by `angle_targ`.
    fn sync_row(distance: f32, angle_targ: f32) -> Option<SyncRow> {
        Some(SyncRow {
            percentage: 1.0,
            distance,
            angle_targ,
        })
    }

    /// [`deathblow_position`] of an attacker at `attacker` of `radius`, the target at the origin looking along +y.
    fn spot_of(attacker: Vec3, radius: f32, rows: [Option<SyncRow>; 5]) -> u8 {
        deathblow_position(attacker, radius, Vec3::ZERO, Vec3::Y, rows)
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: the answer is the 1-based index of the table the chosen spot is from (tables
    /// 118 to 122, `GetSyncPlacement(i + 0x75)` at 0x006A37D3).
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_answers_the_tables_one_based_index() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        let far = sync_row(-2.0, 0.0);
        assert_eq!(spot_of(at, 0.1, [far, far, sync_row(2.0, 0.0), None, None]), 3);
        assert_eq!(spot_of(at, 0.1, [far, far, far, far, sync_row(2.0, 0.0)]), 5);
        assert_eq!(spot_of(at, 0.1, [sync_row(2.0, 0.0), far, far, far, far]), 1);
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: a table whose row is missing or whose Percentage is 0 or less
    /// (`GetSyncPlacement` false) ends the search at once (0x006A37E1) with the best so far, a later nearer spot unread.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_a_row_without_percentage_ends_the_search() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        let with = |percentage| {
            Some(SyncRow {
                percentage,
                distance: 2.0,
                angle_targ: 0.0,
            })
        };
        let first = sync_row(1.5, 0.0);
        for stop in [None, with(0.0), with(-1.0)] {
            assert_eq!(
                spot_of(at, 0.1, [first, stop, sync_row(2.0, 0.0), None, None]),
                1,
                "{stop:?}"
            );
            assert_eq!(
                spot_of(at, 0.1, [stop, sync_row(2.0, 0.0), None, None, None]),
                0,
                "{stop:?}"
            );
        }
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: the spot is the target's position plus its orientation turned by
    /// `FromYawPitchRoll(-AngleTarg, 0, 0)` times `Distance`: AngleTarg -90 puts a target looking along +y's spot along -x,
    /// and the target's own position is added.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_the_spot_is_from_the_target_along_its_turned_orientation() {
        let rows = [sync_row(1.0, -90.0), None, None, None, None];
        assert_eq!(spot_of(Vec3::new(-1.0, 0.0, 0.0), 0.1, rows), 1);
        assert_eq!(spot_of(Vec3::new(1.0, 0.0, 0.0), 0.1, rows), 0);
        let target = Vec3::new(10.0, 20.0, 0.0);
        let straight = [sync_row(1.0, 0.0), None, None, None, None];
        assert_eq!(
            deathblow_position(Vec3::new(10.0, 21.0, 0.0), 0.1, target, Vec3::Y, straight),
            1
        );
        assert_eq!(
            deathblow_position(Vec3::new(0.0, 1.0, 0.0), 0.1, target, Vec3::Y, straight),
            0
        );
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: a spot counts only strictly within `s_deathblowSyncMaxDistance` (0x00C02208) of
    /// the attacker, its squared distance over x, y and z (0x006A3865-0x006A38A4).
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_a_spot_counts_only_within_the_max_distance() {
        let rows = [sync_row(0.0, 0.0), None, None, None, None];
        let max = DEATHBLOW_SYNC_MAX_DISTANCE;
        assert_eq!(spot_of(Vec3::new(0.0, max, 0.0), 0.1, rows), 0);
        assert_eq!(spot_of(Vec3::new(0.0, max - 0.1, 0.0), 0.1, rows), 1);
        // Height counts.
        assert_eq!(spot_of(Vec3::new(0.0, 0.0, max), 0.1, rows), 0);
        assert_eq!(spot_of(Vec3::new(0.0, 0.0, max - 0.1), 0.1, rows), 1);
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: of the spots that count the strictly nearest wins (0x006A38A6), so on a tie
    /// the earlier table keeps it.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_the_nearest_wins_and_a_tie_keeps_the_earlier() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        // Spots 0.5 m short and 0.5 m past the attacker: a tie.
        assert_eq!(
            spot_of(at, 0.1, [sync_row(1.5, 0.0), sync_row(2.5, 0.0), None, None, None]),
            1
        );
        // 0.5 m, then 0.25 m: the later and nearer.
        assert_eq!(
            spot_of(at, 0.1, [sync_row(1.5, 0.0), sync_row(1.75, 0.0), None, None, None]),
            2
        );
        // 0.25 m, then 0.5 m: the earlier and nearer.
        assert_eq!(
            spot_of(at, 0.1, [sync_row(1.75, 0.0), sync_row(1.5, 0.0), None, None, None]),
            1
        );
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: a counting spot strictly within the attacker's personal space squared (slot
    /// 0x9C, `PersonalSpace` 0x006A21A0, called twice and multiplied, 0x006A38C5-0x006A38F4) is taken at once, a later nearer
    /// spot unread.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_a_spot_within_personal_space_is_taken_at_once() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        let rows = [sync_row(1.5, 0.0), sync_row(2.0, 0.0), None, None, None];
        // 0.5 m out: inside a 0.6 personal space, taken.
        assert_eq!(spot_of(at, 0.6, rows), 1);
        // On a 0.5 personal space's edge: not within, the search goes on to the exact spot.
        assert_eq!(spot_of(at, 0.5, rows), 2);
    }

    /// `FindDeathblowSyncPlacement` 0x006A3780: 0 when no spot counts (`local_7c` 0 at 0x006A379B, returned at 0x006A3909).
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_answers_zero_when_no_spot_counts() {
        let at = Vec3::new(0.0, 2.0, 0.0);
        assert_eq!(spot_of(at, 0.1, [None; 5]), 0);
        let far = sync_row(-2.0, 0.0);
        assert_eq!(spot_of(at, 0.1, [far; 5]), 0);
    }

    /// `Commands::DeathblowStart` (0x00745E10) asks `FindDeathblowSyncPlacement` 0x006A3780 for a large creature (ValidDeathBlows
    /// 2): the rows read are the target's appearance row (+0x7B0 +0x58) of tables 118 to 122, and the radius is the attacker's
    /// PerSpace (`PersonalSpace` 0x006A21A0), not the target's.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_reads_the_targets_row_and_the_attackers_personal_space() {
        /// Fixture: the target's apr_base row, the one the sync tables hold.
        const LARGE: i32 = 7;
        /// Fixture: another large creature's row, with no sync rows.
        const OTHER: i32 = 8;
        /// Fixture: the attacker's apr_base row.
        const ATTACKER_ROW: i32 = 2;
        struct Large;
        impl crate::world::game::Data for Large {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == TABLE_APPEARANCE && column == "ValidDeathBlows" && (row == LARGE || row == OTHER))
                    .then_some(2)
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                if table == TABLE_APPEARANCE && column == "PerSpace" {
                    // The attacker's and the target's 0.6, any other row 0.35.
                    return Some(if row == ATTACKER_ROW || row == LARGE { 0.6 } else { 0.35 });
                }
                if row != LARGE || !(TABLE_SYNC_PLACEMENT..TABLE_SYNC_PLACEMENT + 5).contains(&table) {
                    return None;
                }
                match column {
                    "Percentage" => Some(1.0),
                    "AngleTarg" => Some(0.0),
                    // Table 118's spot 1.5 m out, 119's 2.0: the attacker 2 m out is 0.5 m from the first.
                    "Distance" => Some(1.5 + 0.5 * (table - TABLE_SYNC_PLACEMENT) as f32),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let placement = |target_row: i32, attacker_row: i32| {
            let mut w = World::default();
            let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::new(0.0, 2.0, 0.0));
            w.get_mut(a).unwrap().appearance = attacker_row;
            let t = w.add(ObjectType::Creature, "t", "t", 0, Vec3::ZERO);
            w.get_mut(t).unwrap().appearance = target_row;
            w.get_mut(t).unwrap().set_facing(0.0);
            let mut f = Functions::new(&mut w);
            f.data = Some(&Large);
            deathblow_choice(&f, a, t, 0, false, Some((1, 1)), None, None, &mut || 0).placement
        };
        // Within the attacker's 0.6: the first spot at once.
        assert_eq!(placement(LARGE, ATTACKER_ROW), 1);
        // An attacker of 0.35 (the target still 0.6): the search goes on to the exact second spot.
        assert_eq!(placement(LARGE, ATTACKER_ROW + 1), 2);
        // A target row with no sync rows: none, which the start makes the first.
        assert_eq!(placement(OTHER, ATTACKER_ROW), 1);
    }

    /// Table 102 of 24 rows whose listed rows hold a blade (PiercingType 1) in one weapon (WeaponWield 1), every other column
    /// 0, and no other row reading: the key a deathblow with no target looks up when the host gives the attacker's
    /// PiercingType and WeaponWield as (1, 1).
    struct SyncRows(Vec<i32>);

    impl crate::world::game::Data for SyncRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH && self.0.contains(&row))
                .then_some(i32::from(matches!(column, "PiercingType" | "WeaponWield")))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH).then_some(24)
        }
    }

    /// Table 102 as plain cells: its row count, and each row's ID with its PiercingType, Position, Appearance, WeaponWield
    /// and Partsbased, `None` a cell the getter does not answer.
    struct Table102 {
        count: i32,
        rows: Vec<(i32, [Option<i32>; 5])>,
    }

    impl crate::world::game::Data for Table102 {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH).then_some(())?;
            let column = ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"]
                .iter()
                .position(|c| *c == column)?;
            self.rows.iter().find(|(id, _)| *id == row)?.1[column]
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH).then_some(self.count)
        }
    }

    /// A row of table 102 of a blade (PiercingType 1) in one weapon (WeaponWield 1), every other column 0.
    fn blade_row(id: i32) -> (i32, [Option<i32>; 5]) {
        (id, [Some(1), Some(0), Some(0), Some(1), Some(0)])
    }

    /// The row a deathblow with no target, a blade in one weapon, picks from `table` with each rand() answering `roll`, and
    /// how many were drawn.
    fn picked_from(table: &Table102, roll: u32) -> (i32, u32) {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(table);
        let mut drawn = 0;
        let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some((1, 1)), None, None, &mut || {
            drawn += 1;
            roll
        });
        (choice.row, drawn)
    }

    /// `Load` (0x00A3B240) reads the row IDs from 1 up to, not including, the table's row count (the counter from 1, `JLE` at
    /// 0x00A3B321, `JL` at 0x00A3B4D4): row 0 and a row at the count are never filed, and a table of one row files nothing.
    #[test]
    fn load_0x00a3b240_reads_the_row_ids_from_1_below_the_tables_count() {
        let rows = vec![blade_row(0), blade_row(1), blade_row(2), blade_row(3)];
        let table = Table102 { count: 3, rows };
        assert_eq!(picked_from(&table, 0), (1, 1));
        assert_eq!(picked_from(&table, 1), (2, 1));
        // Two rows filed: rand() % 2.
        assert_eq!(picked_from(&table, 2), (1, 1));
        let one = Table102 {
            count: 1,
            rows: table.rows.clone(),
        };
        assert_eq!(picked_from(&one, 0), (0, 0));
        let none = Table102 {
            count: 0,
            rows: table.rows,
        };
        assert_eq!(picked_from(&none, 0), (0, 0));
    }

    /// `Load` (0x00A3B240) files a row only where `ReadRowColumns` reads every column of all three lists (`AND BL, AL` at
    /// 0x00A3B3A6 and 0x00A3B3B5, `JZ` at 0x00A3B3B7): a row missing any one of the five cells is never picked, not filed
    /// as 0 in that column.
    #[test]
    fn load_0x00a3b240_skips_a_row_missing_any_cell() {
        let mut rows = vec![blade_row(1)];
        for missing in 0..5 {
            let (id, mut cells) = blade_row(2 + missing as i32);
            cells[missing] = None;
            rows.push((id, cells));
        }
        rows.push(blade_row(7));
        let table = Table102 { count: 8, rows };
        assert_eq!(picked_from(&table, 0), (1, 1));
        assert_eq!(picked_from(&table, 1), (7, 1));
        assert_eq!(picked_from(&table, 2), (1, 1));
        assert_eq!(picked_from(&table, 3), (7, 1));
    }

    /// `Load` (0x00A3B240) files the row's ID (the counter pushed at 0x00A3B493): rows 4 and 9 of a table whose other rows
    /// have no cells, and so are skipped, are answered as 4 and 9, not as their places among the rows filed.
    #[test]
    fn load_0x00a3b240_files_the_row_ids() {
        let table = Table102 {
            count: 10,
            rows: vec![blade_row(4), blade_row(9)],
        };
        assert_eq!(picked_from(&table, 0), (4, 1));
        assert_eq!(picked_from(&table, 1), (9, 1));
    }

    /// The row a deathblow with no target picks from `rows` (`PickRandomAnimation` 0x00A3A510 asking `PickRandomRow`
    /// 0x00A3A4A0), each rand() answering `roll`, and how many were drawn.
    fn picked(rows: Vec<i32>, roll: u32) -> (i32, u32) {
        let table = SyncRows(rows);
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(&table);
        let mut drawn = 0;
        let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some((1, 1)), None, None, &mut || {
            drawn += 1;
            roll
        });
        (choice.row, drawn)
    }

    /// `PickRandomRow` (0x00A3A4A0): a key with no rows answers 0 (0x00A3A4B0 to 0x00A3A4C4, `XOR EAX,EAX` at 0x00A3A505)
    /// and draws nothing.
    #[test]
    fn pick_random_row_0x00a3a4a0_no_rows_answers_zero_and_draws_nothing() {
        assert_eq!(picked(Vec::new(), 5), (0, 0));
    }

    /// One row is answered with no draw (`CMP ESI,0x1 / JBE` at 0x00A3A4CC jumps over the rand() call): the C runtime's
    /// stream is left where it stood.
    #[test]
    fn pick_random_row_0x00a3a4a0_one_row_is_answered_with_no_draw() {
        assert_eq!(picked(vec![7], 5), (7, 0));
    }

    /// Several rows draw rand() once (0x00A3A4CE) and answer the one at rand() % n (`DIV ESI` 0x00A3A4D5) in the table's
    /// order.
    #[test]
    fn pick_random_row_0x00a3a4a0_several_rows_answer_rand_mod_n() {
        assert_eq!(picked(vec![3, 9, 15], 4), (9, 1));
        assert_eq!(picked(vec![3, 9, 15], 5), (15, 1));
        assert_eq!(picked(vec![3, 9, 15], 6), (3, 1));
    }

    /// Table 102's columns: PiercingType, Position, Appearance, WeaponWield, Partsbased.
    fn sync_key(piercing: u32, position: u32, look: u32, wield: u32, partsbased: u32) -> SyncDeathKey {
        SyncDeathKey {
            piercing,
            position,
            look,
            wield,
            partsbased,
        }
    }

    /// `pick_random_animation` of `key` over `rows`, each rand() answering `roll`: the row, the list's length and the draws.
    fn animation_of(rows: &[(i32, SyncDeathKey)], key: SyncDeathKey, roll: u32) -> (i32, usize, u32) {
        let mut drawn = 0;
        let (row, n) = pick_random_animation(rows, key, &mut || {
            drawn += 1;
            roll
        });
        (row, n, drawn)
    }

    /// `PickRandomAnimation` (0x00A3A510) answers `PickRandomRow` (0x00A3A52C) of the packed key's list: none 0 with no
    /// draw, one its row with no draw, several the row at rand() % n with one draw.
    #[test]
    fn pick_random_animation_0x00a3a510_picks_from_the_keys_list() {
        let blade = sync_key(1, 0, 0, 1, 0);
        let rows = [(5, blade), (6, blade), (7, blade), (8, sync_key(1, 1, 1, 0, 0))];
        assert_eq!(animation_of(&rows, sync_key(1, 1, 1, 0, 0), 4), (8, 1, 0));
        assert_eq!(animation_of(&rows, blade, 4), (6, 3, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 1, 0, 0, 0), 4), (0, 0, 0));
    }

    /// PiercingType (the first field) is filed by `(row & key) == row` (`Load` 0x00A3B5F4): a blade's key (1) finds the
    /// blunt rows (0) too, a blunt key only its own.
    #[test]
    fn pick_random_animation_0x00a3a510_a_blade_finds_the_blunt_rows_too() {
        let rows = [(1, sync_key(0, 0, 0, 1, 0)), (2, sync_key(1, 0, 0, 1, 0))];
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 1), (2, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 0), (1, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(0, 0, 0, 1, 0), 1), (1, 1, 0));
    }

    /// Position, Appearance and WeaponWield (the second field) are filed by equality (`Load` 0x00A3B5FB): a wield of 3
    /// finds neither the rows of 1 nor of 2, and another Position or Appearance finds nothing.
    #[test]
    fn pick_random_animation_0x00a3a510_position_appearance_and_wield_match_exactly() {
        let rows = [
            (1, sync_key(1, 0, 0, 1, 0)),
            (2, sync_key(1, 0, 0, 2, 0)),
            (3, sync_key(1, 1, 1, 0, 0)),
        ];
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 1), (1, 1, 0));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 3, 0), 1), (0, 0, 0));
        assert_eq!(animation_of(&rows, sync_key(1, 1, 0, 0, 0), 1), (0, 0, 0));
        assert_eq!(animation_of(&rows, sync_key(1, 1, 1, 0, 0), 1), (3, 1, 0));
    }

    /// Partsbased (the third field) is filed by a shared bit, equality, or a row of 0 under a key not 0 (`Load`
    /// 0x00A3B6AA to 0x00A3B726): gore (1) finds the rows of 0 and 1 but not of 2; no gore (0) only the rows of 0.
    #[test]
    fn pick_random_animation_0x00a3a510_a_partsbased_row_of_0_serves_gore_too() {
        let rows = [
            (1, sync_key(1, 0, 0, 1, 0)),
            (2, sync_key(1, 0, 0, 1, 1)),
            (3, sync_key(1, 0, 0, 1, 2)),
        ];
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 1), 1), (2, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 1), (1, 1, 0));
        // A key of 2 finds the rows of 0 and 2, not 1 (no shared bit).
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 2), 0), (1, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 2), 1), (3, 2, 1));
    }

    /// A key's rows are listed in the order of their own packed keys (the map `Load` walks, 0x00A3B240: PiercingType above
    /// the second field above Partsbased), and in the table's order within one packed key.
    #[test]
    fn pick_random_animation_0x00a3a510_lists_the_rows_by_their_packed_keys() {
        let rows = [
            (1, sync_key(1, 0, 0, 1, 1)),
            (2, sync_key(0, 0, 0, 1, 0)),
            (3, sync_key(1, 0, 0, 1, 0)),
            (4, sync_key(0, 0, 0, 1, 0)),
        ];
        let key = sync_key(1, 0, 0, 1, 1);
        let picks: Vec<i32> = (0..4).map(|roll| animation_of(&rows, key, roll).0).collect();
        assert_eq!(picks, [2, 4, 3, 1]);
    }

    /// The key is packed unmasked (`PackBitList` 0x00A3A3B0, `PackKey` 0x00A3A340), each column as wide as its largest
    /// value: a wield of 2 in a 1-bit field reads back as Appearance 1 with wield 0; a PiercingType past the whole key's
    /// width is a key `Load` filed nothing under.
    #[test]
    fn pick_random_animation_0x00a3a510_a_value_too_wide_spills_into_the_field_above() {
        let rows = [(5, sync_key(0, 0, 1, 0, 0)), (6, sync_key(1, 0, 0, 1, 1))];
        assert_eq!(animation_of(&rows, sync_key(0, 0, 0, 2, 0), 1), (5, 1, 0));
        assert_eq!(animation_of(&rows, sync_key(2, 0, 0, 1, 1), 1), (0, 0, 0));
    }

    /// Table 102 of eight rows, three of them reading, every other row reading nothing: row 2 blunt (PiercingType 0) in one
    /// weapon (WeaponWield 1), row 4 a blade (1) in one weapon, row 6 a blade in WeaponWield 2, their other columns 0.
    struct WeaponRows;

    impl crate::world::game::Data for WeaponRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != TABLE_SYNC_DEATH || !matches!(row, 2 | 4 | 6) {
                return None;
            }
            match (row, column) {
                (4 | 6, "PiercingType") => Some(1),
                (2 | 4, "WeaponWield") => Some(1),
                (6, "WeaponWield") => Some(2),
                _ => Some(0),
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH).then_some(8)
        }
    }

    /// `Commands::DeathblowStart` (the call at 0x0074613F) looks a deathblow with no target up by the attacker's
    /// PiercingType and weapon style, everything of the target's 0: a blade (the item's 1) in one weapon finds the blunt
    /// row before its own, a blunt weapon (the item's 2, the table's 0) only the blunt row with no draw, and a blade in
    /// WeaponWield 2 only that row.
    #[test]
    fn pick_random_animation_0x00a3a510_a_deathblow_with_no_target_is_looked_up_by_its_weapon() {
        let choice = |standin: (i32, i32), roll: u32| {
            let mut w = World::default();
            let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
            let mut f = Functions::new(&mut w);
            f.data = Some(&WeaponRows);
            let mut drawn = 0;
            let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some(standin), None, None, &mut || {
                drawn += 1;
                roll
            });
            (choice.row, drawn)
        };
        assert_eq!(choice((1, 1), 0), (2, 1));
        assert_eq!(choice((1, 1), 1), (4, 1));
        assert_eq!(choice((2, 1), 1), (2, 0));
        assert_eq!(choice((1, 2), 1), (6, 0));
    }

    /// The two hands' results are animated as one (`Combat::MergeAttackResults` 0x0069F530): a critical is a hit, a lone
    /// backstab stays a backstab (its own row, 2006), a hit with a miss is a hit, and a mix the table has no row for is 0: no
    /// clip at all (`Swing` 0x007A8991 `JZ 0x007a8a7f`). Branches covered: 0x0069F555 (b 0), 0x0069F54C (a 0), 0x0069F563/
    /// 0x0069F567 (a 1), 0x0069F574/0x0069F579 (a 3), 0x0069F582 (a 4), the 0 tails; GetSwingResults 0x006A40F7, 0x006A4100/
    /// 0x006A4109 and 0x006A4133 (the dual wielder's bits).
    #[test]
    fn the_hands_results_merge_into_the_one_the_clip_is_picked_by() {
        assert_eq!(merge_attack_results(2, 0), 1);
        assert_eq!(merge_attack_results(9, 0), 9);
        assert_eq!(merge_attack_results(0, 3), 3);
        assert_eq!(merge_attack_results(1, 3), 1);
        assert_eq!(merge_attack_results(3, 2), 1);
        assert_eq!(merge_attack_results(3, 3), 3);
        assert_eq!(merge_attack_results(4, 3), 1);
        assert_eq!(merge_attack_results(1, 9), 0);
        assert_eq!(merge_attack_results(9, 1), 0);
        assert_eq!(merge_attack_results(5, 1), 0);
        // The swing fails with no result or a deathblow in either hand (GetSwingResults 0x006A40D0); a dual wielder's mask
        // names the hands that attacked, any other creature's is 3.
        assert_eq!(swing_results(0, 0, 0), None);
        assert_eq!(swing_results(1, RESULT_DEATHBLOW, 2), None);
        assert_eq!(swing_results(9, 0, 1), Some((9, 3)));
        assert_eq!(swing_results(0, 2, 2), Some((1, 2)));
        assert_eq!(swing_results(5, 0, 2), Some((5, 0)));
    }

    /// 0x006A40F1-0x006A40F7: both hands 0 answer false (0x006A418A `XOR AL, AL`), whatever the weapon style.
    #[test]
    fn get_swing_results_0x006a40d0_fails_with_both_hands_empty() {
        for style in [0, 1, 2, 3] {
            assert_eq!(swing_results(0, 0, style), None, "style {style}");
        }
    }

    /// 0x006A40FD and 0x006A4106 `CMP ESI|EDI, 0x4; JZ 0x006a418a`: a deathblow in either hand fails, whatever the other is.
    #[test]
    fn get_swing_results_0x006a40d0_fails_with_a_deathblow_in_either_hand() {
        for other in [0, 1, 2, RESULT_MISS, RESULT_DEATHBLOW, RESULT_BLOCKED, 9] {
            for style in [0, 2] {
                assert_eq!(
                    swing_results(RESULT_DEATHBLOW, other, style),
                    None,
                    "main 4, off {other}"
                );
                assert_eq!(
                    swing_results(other, RESULT_DEATHBLOW, style),
                    None,
                    "main {other}, off 4"
                );
            }
        }
    }

    /// 0x006A4177 `CALL MergeAttackResults` (0x0069F530), stored at 0x006A4182: the answer's result is the hands' merge, a lone
    /// hand's standing (a backstab 9 with no off hand stays 9).
    #[test]
    fn get_swing_results_0x006a40d0_answers_the_merged_result() {
        for (main, off) in [
            (1, 0),
            (9, 0),
            (0, 9),
            (0, RESULT_MISS),
            (1, RESULT_MISS),
            (RESULT_MISS, RESULT_MISS),
            (1, 9),
            (RESULT_BLOCKED, 0),
        ] {
            assert_eq!(
                swing_results(main, off, 0).map(|(result, _)| result),
                Some(merge_attack_results(main, off)),
                "{main} {off}"
            );
        }
        assert_eq!(swing_results(9, 0, 0), Some((9, 3)));
        assert_eq!(swing_results(RESULT_MISS, RESULT_MISS, 0), Some((RESULT_MISS, 3)));
        assert_eq!(
            swing_results(1, 9, 0),
            Some((0, 3)),
            "a hit beside a backstab merges to 0"
        );
    }

    /// 0x006A410B and 0x006A4115: a 2 (a critical) counts as 1 before the merge and the hand bits.
    #[test]
    fn get_swing_results_0x006a40d0_counts_a_critical_as_a_hit() {
        assert_eq!(swing_results(2, 0, 0), Some((1, 3)));
        assert_eq!(swing_results(2, RESULT_MISS, 0), swing_results(1, RESULT_MISS, 0));
        assert_eq!(swing_results(2, 2, 2), Some((1, 3)));
        assert_eq!(
            swing_results(RESULT_BLOCKED, 2, 2),
            Some((0, 2)),
            "the off hand's 2 sets bit 1"
        );
    }

    /// 0x006A4125 `MOV [EDX], 0x3` and 0x006A4133 `JNZ 0x006a4173`: a creature whose weapon style is not 2 has mask 3, every
    /// hand, whatever its hands' results.
    #[test]
    fn get_swing_results_0x006a40d0_mask_is_every_hand_but_for_dual_weapons() {
        for style in [0, 1, 3, 4] {
            for (main, off) in [(1, 0), (0, 1), (RESULT_BLOCKED, 0), (0, RESULT_BLOCKED), (9, 9)] {
                assert_eq!(
                    swing_results(main, off, style).map(|(_, mask)| mask),
                    Some(3),
                    "style {style}: {main} {off}"
                );
            }
        }
    }

    /// 0x006A4135-0x006A4171, weapon style 2: bit 0 for a main hand of 1, 2, 3 or 9, bit 1 for an off hand so; any other
    /// result sets no bit, and the mask can be 0.
    #[test]
    fn get_swing_results_0x006a40d0_dual_weapons_mask_names_the_hands_that_landed() {
        let mask = |main: i32, off: i32| swing_results(main, off, 2).map(|(_, mask)| mask);
        for landed in [1, 2, RESULT_MISS, 9] {
            assert_eq!(mask(landed, 0), Some(1), "main {landed}");
            assert_eq!(mask(0, landed), Some(2), "off {landed}");
            assert_eq!(mask(landed, RESULT_MISS), Some(3), "main {landed}, off 3");
            assert_eq!(mask(RESULT_BLOCKED, landed), Some(2), "main 5, off {landed}");
        }
        assert_eq!(mask(RESULT_BLOCKED, 0), Some(0));
        assert_eq!(mask(RESULT_BLOCKED, 7), Some(0));
        assert_eq!(mask(6, RESULT_BLOCKED), Some(0));
    }

    /// `GetWeaponStyle` (0x006A3C30, at 0x006A412B) reads the combat block's +0x5C when asked: the swing's key follows the
    /// creature's weapon style as it is now, so a creature whose set changed to two weapons gets the per-hand mask.
    #[test]
    fn get_swing_results_0x006a40d0_reads_the_weapon_style_as_it_is_now() {
        let (mut world, _, attacker, _) = fight(1, 0);
        // A main hand's hit with the off hand idle: the merge is 1 (0x0069F555), only the mask follows the style.
        let swing = swing_of(1);
        let key = |world: &World| {
            swing_key(
                &swing,
                0,
                crate::world::creature::weapon_style(world.get(attacker).unwrap()),
            )
        };
        assert_eq!(key(&world), (1, 3));
        world
            .get_mut(attacker)
            .unwrap()
            .state
            .insert(crate::world::creature::WEAPON_STYLE, 2);
        assert_eq!(key(&world), (1, 1));
        world
            .get_mut(attacker)
            .unwrap()
            .state
            .insert(crate::world::creature::WEAPON_STYLE, 3);
        assert_eq!(key(&world), (1, 3));
    }

    /// A false answer writes neither result nor mask (0x006A418A returns before 0x006A4125): the swing's key is result 0
    /// over mask 3, which plays nothing, even for a dual wielder.
    #[test]
    fn get_swing_results_0x006a40d0_a_failure_leaves_the_key_empty() {
        let mut swing = swing_of(RESULT_DEATHBLOW);
        swing.hands[1].result = 1;
        assert_eq!(swing_key(&swing, 0, 2), (0, 3));
        let mut empty = swing_of(0);
        empty.hands[1].result = 0;
        assert_eq!(swing_key(&empty, 0, 2), (0, 3));
        assert_eq!(swing_key(&empty, 0, 0), (0, 3));
    }

    /// A forced result (CommandAttack's nForcedResult) plays that result and runs no COMMAND_PENDING, so no roll is made and the
    /// records stay empty: the swing deals no damage (`Swing` 0x007A893E `JNZ 0x007a8980`, 0x007A8984 the mask 3). A shot's
    /// forced result is its main hand's (`ShotPending` 0x007A6554 `JNZ 0x007a663a`, 0x007A6641).
    #[test]
    fn a_forced_attack_rolls_nothing_and_strikes_with_no_record() {
        for ranged in [false, true] {
            let (mut world, mut scripts, attacker, target) = fight(1, 0);
            world.get_mut(attacker).unwrap().current.as_mut().unwrap().ints = vec![RESULT_MISS];
            let mut f = Functions::new(&mut world);
            f.scripts = Some(&mut scripts);
            let swing = attack_pending(&mut f, attacker, target, ranged).unwrap();
            assert_eq!(swing.duration, None, "the scripts did not run");
            assert_eq!(swing_key(&swing, forced_result(&world, attacker), 0), (RESULT_MISS, 3));
            let main = world.get(attacker).unwrap().creature.attack.hands[0].result;
            assert_eq!(main, if ranged { RESULT_MISS } else { 0 }, "ranged {ranged}");
        }
    }

    /// A shot's step tests the shooter as the swing does, with its own codes (ShotPending 0x007A6490): −3 for a dead shooter,
    /// −8 where it may not fight; then only the command's result decides, not the hands'. Branches: 0x007A6502 (`JZ 0x007a6677`,
    /// −3), 0x007A6512 (−8), 0x007A65FC (`JZ 0x007a6645`, −1).
    #[test]
    fn a_shot_refuses_a_dead_or_disabled_shooter_and_reads_only_the_command_result() {
        let run = |world: &mut World, scripts: &mut Table, attacker, target| {
            let mut f = Functions::new(world);
            f.scripts = Some(scripts);
            attack_pending(&mut f, attacker, target, true)
        };
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        world.get_mut(attacker).unwrap().command_result = 1;
        assert!(
            run(&mut world, &mut scripts, attacker, target).is_ok(),
            "no hand set, the command result 1"
        );
        world.get_mut(attacker).unwrap().command_result = 0;
        assert_eq!(run(&mut world, &mut scripts, attacker, target), Err(FAILED));
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            run(&mut world, &mut scripts, attacker, target),
            Err(crate::game::combat::ability::DISABLED)
        );
        world.set_dead_for_test(attacker, true);
        assert_eq!(run(&mut world, &mut scripts, attacker, target), Err(NO_SHOOTER));
    }

    fn shot(world: &mut World, scripts: &mut Table, attacker: u32, target: u32) -> Result<Swing, i32> {
        let mut f = Functions::new(world);
        f.scripts = Some(scripts);
        attack_pending(&mut f, attacker, target, true)
    }

    /// `ShotPending` 0x007A64ED: a shooter that is no creature (slot +0x10 null) answers -3 (0x007A6677) before anything else,
    /// so even with no target, and runs no event.
    #[test]
    fn shot_pending_0x007a6490_a_shooter_not_a_creature_is_minus_three() {
        let (mut world, mut scripts, _, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(target).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.get_mut(placeable).unwrap().state.insert("health", 5);
        assert_eq!(shot(&mut world, &mut scripts, placeable, target), Err(NO_SHOOTER));
        assert_eq!(
            shot(&mut world, &mut scripts, placeable, OBJECT_INVALID),
            Err(NO_SHOOTER)
        );
        assert_eq!(shot(&mut world, &mut scripts, OBJECT_INVALID, target), Err(NO_SHOOTER));
    }

    /// 0x007A6502 before 0x007A6510 and 0x007A6530: a dead shooter answers -3 even disabled and with its target gone, and runs
    /// no event.
    #[test]
    fn shot_pending_0x007a6490_a_dead_shooter_is_minus_three_before_its_flags_and_target() {
        let (mut world, mut scripts, attacker, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        world.set_dead_for_test(attacker, true);
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(NO_SHOOTER)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// 0x007A6510 `TEST AL, 0x4` before 0x007A6530: a living shooter with bit 4 of its effects' flags answers -8 even with
    /// its target gone, and runs no event.
    #[test]
    fn shot_pending_0x007a6490_a_disabled_shooter_is_minus_eight_before_its_target() {
        let (mut world, mut scripts, attacker, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(crate::game::combat::ability::DISABLED)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// 0x007A6530 `TEST EBX, EBX; JZ 0x007a665d`: a target that is no object answers -7 and runs no event.
    #[test]
    fn shot_pending_0x007a6490_a_target_gone_is_minus_seven() {
        let (mut world, mut scripts, attacker, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(TARGET_DESTROYED)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// 0x007A6538 `ForScript_IsDead` (0x00695300, health at or below 0, of whatever object the target is): a dead creature
    /// and a placeable with no health left answer -7 and run no event; a placeable with health is shot at.
    #[test]
    fn shot_pending_0x007a6490_a_dead_target_of_any_kind_is_minus_seven() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        crate::test_support::set_health(&mut world, target, 0.0);
        assert_eq!(shot(&mut world, &mut scripts, attacker, target), Err(TARGET_DESTROYED));
        let area = world.get(target).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(placeable).unwrap().state.insert("health", 0);
        assert_eq!(
            shot(&mut world, &mut scripts, attacker, placeable),
            Err(TARGET_DESTROYED)
        );
        assert!(!pending_ran(&world, attacker));
        world.get_mut(placeable).unwrap().state.insert("health", 3);
        assert!(shot(&mut world, &mut scripts, attacker, placeable).is_ok());
        assert!(pending_ran(&world, attacker));
    }

    /// The swing asks the same `ForScript_IsDead` (0x007A8892, `JNZ 0x007a8bf8`) of any object: a placeable with no health
    /// left is -7 to it, as are a dead creature and a target that is no object (0x007A888A); none of them runs the scripts.
    #[test]
    fn swing_0x007a87c0_a_placeable_with_no_health_is_minus_seven() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(target).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(placeable).unwrap().state.insert("health", 0);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, placeable),
            Err(TARGET_DESTROYED)
        );
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(TARGET_DESTROYED)
        );
        crate::test_support::set_health(&mut world, target, 0.0);
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, target),
            Err(TARGET_DESTROYED)
        );
        assert!(!pending_ran(&world, attacker));
    }

    /// `Swing` 0x007A880B and 0x007A8820 (`JZ 0x007a8965`, -1), on every run: an attacker that is no creature, no object or a
    /// dead creature fails -1, not the shot's -3.
    #[test]
    fn swing_0x007a87c0_an_attacker_not_a_creature_or_dead_is_minus_one() {
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        world.get_mut(chest).unwrap().state.insert("health", 5);
        assert_eq!(swing_run_failure(&Functions::new(&mut world), chest), Some(FAILED));
        assert_eq!(
            swing_run_failure(&Functions::new(&mut world), OBJECT_INVALID),
            Some(FAILED)
        );
        assert_eq!(swing_run_failure(&Functions::new(&mut world), attacker), None);
        assert_eq!(pending(&mut world, &mut scripts, chest, target), Err(FAILED));
        world.set_dead_for_test(attacker, true);
        assert_eq!(swing_run_failure(&Functions::new(&mut world), attacker), Some(FAILED));
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
    }

    /// 0x007A8830 (`TEST AL, 0x4`, -8): a living attacker with bit 4 of its effects' flags fails -8, before its target is looked
    /// at (a target gone is still -8).
    #[test]
    fn swing_0x007a87c0_a_disabled_attacker_is_minus_eight_before_its_target() {
        let (mut world, mut scripts, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_SWING_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            swing_run_failure(&Functions::new(&mut world), attacker),
            Some(crate::game::combat::ability::DISABLED)
        );
        assert_eq!(
            pending(&mut world, &mut scripts, attacker, OBJECT_INVALID),
            Err(crate::game::combat::ability::DISABLED)
        );
    }

    /// 0x007A88A9 (`InStrikingReach` false, `JZ 0x007a8965`): a target out of striking reach fails -1 before the scripts run, so
    /// its records stay as they were.
    #[test]
    fn swing_0x007a87c0_out_of_striking_reach_is_minus_one_without_the_scripts() {
        let (mut world, mut scripts, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().position = Vec3::new(30.0, 0.0, 0.0);
        assert_eq!(pending(&mut world, &mut scripts, attacker, target), Err(FAILED));
        assert_eq!(world.get(attacker).unwrap().creature.attack.hands[0].result, 0);
    }

    /// 0x007A88E9 `FABS`, 0x007A88F3 `FCOMP` with 60, 0x007A88FE `TEST AH, 0x41; JZ`: an elevation of the target's position over
    /// 60 degrees, above or below, fails -1; under it the swing goes on.
    #[test]
    fn swing_0x007a87c0_more_than_sixty_degrees_of_elevation_is_minus_one() {
        let height = |degrees: f32| 2.0 * degrees.to_radians().tan();
        for (z, ok) in [
            (height(59.0), true),
            (height(61.0), false),
            (-height(61.0), false),
            (-height(59.0), true),
        ] {
            let (mut world, mut scripts, attacker, target) = fight(1, 0);
            world.get_mut(target).unwrap().position = Vec3::new(2.0, 0.0, z);
            let got = pending(&mut world, &mut scripts, attacker, target);
            assert_eq!(got.is_ok(), ok, "z {z}: {got:?}");
            if !ok {
                assert_eq!(got, Err(FAILED));
            }
        }
    }

    /// 0x007A8B31 `Vector3::Magnitude` of the attacker's place less its ring place, all three axes: an attacker straight under
    /// its place, a metre below it, is off it and lunges.
    #[test]
    fn swing_0x007a87c0_the_lunges_least_distance_is_in_three_dimensions() {
        let raised = |_: Vec2| Some(1.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        let mut f = crate::world::game::human_spaces(&mut world);
        let spot = swing_lunge(&mut f, attacker, target, &raised)
            .unwrap()
            .expect("a lunge");
        assert!((spot.z - 1.0).abs() < 1e-6, "the place stands on the cell: {spot:?}");
        let under = Vec3::new(spot.x, spot.y, 0.0);
        world.get_mut(attacker).unwrap().position = under;
        world.get_mut(attacker).unwrap().creature.lunging = false;
        let f = crate::world::game::human_spaces(&mut world);
        let way = crate::game::combat::melee_ring::striking_point(&f, target, under) - spot;
        world.get_mut(attacker).unwrap().orientation = Vec3::new(way.x, way.y, 0.0).normalized();
        let mut f = crate::world::game::human_spaces(&mut world);
        assert!(swing_lunge(&mut f, attacker, target, &raised).unwrap().is_some());
    }

    /// 0x007A8B8E `FCOMP double [0x00af7068]` (30), 0x007A8B99 `TEST AH, 0x5; JP`: the lunge starts with the facing 29 degrees
    /// off the way from the place to the strike point, and not at 31.
    #[test]
    fn swing_0x007a87c0_the_lunge_needs_the_facing_within_thirty_degrees() {
        let open = |_: Vec2| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        let here = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().position = here;
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        let mut f = crate::world::game::human_spaces(&mut world);
        let spot = swing_lunge(&mut f, attacker, target, &open).unwrap().expect("a lunge");
        let way = crate::game::combat::melee_ring::striking_point(&f, target, here) - spot;
        let bearing = way.to_angle();
        for (off, lunges) in [(29.0, true), (-29.0, true), (31.0, false), (-31.0, false)] {
            world.get_mut(attacker).unwrap().creature.lunging = false;
            world.get_mut(attacker).unwrap().set_facing(bearing + off);
            let mut f = crate::world::game::human_spaces(&mut world);
            let got = swing_lunge(&mut f, attacker, target, &open).unwrap();
            assert_eq!(got.is_some(), lunges, "{off} degrees off");
        }
        assert_eq!(LUNGE_CONE, 30.0);
    }

    /// 0x007A6554 `JNZ 0x007a663a`: a forced result runs no COMMAND_PENDING, so the command result is never asked
    /// (0x007A6643 `JMP 0x007a6602`): the shot goes on with the command result 0.
    #[test]
    fn shot_pending_0x007a6490_a_forced_shot_runs_no_event_and_ignores_the_command_result() {
        let (mut world, mut scripts, attacker, target) = fight(0, 0);
        world.get_mut(attacker).unwrap().current.as_mut().unwrap().ints = vec![RESULT_MISS];
        world.get_mut(attacker).unwrap().command_result = 0;
        let swing = shot(&mut world, &mut scripts, attacker, target).unwrap();
        assert_eq!(swing.duration, None, "the scripts did not run");
        assert_eq!(swing.hands[0].result, RESULT_MISS);
        assert_eq!(
            world.get(attacker).unwrap().creature.attack.hands[0].result,
            RESULT_MISS
        );
    }

    /// 0x007A6591..0x007A65EB: the shot's COMMAND_PENDING (0x23 at 0x007A659A) runs at once on the shooter's script, its
    /// creator the shooter (0x007A6591), ints 0 and 1 both 1 (0x007A65A7, 0x007A65B4), objects the shooter then the target
    /// (0x007A65C7, 0x007A65DF).
    #[test]
    fn shot_pending_0x007a6490_raises_command_pending_with_ones_and_shooter_then_target() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        assert!(shot(&mut world, &mut scripts, attacker, target).is_ok());
        let locals = &world.get(attacker).unwrap().locals;
        assert_eq!(locals.ints.get("kind"), Some(&COMMAND_PENDING));
        assert_eq!(locals.objects.get("creator"), Some(&attacker));
        assert_eq!(locals.ints.get("i0"), Some(&1));
        assert_eq!(locals.ints.get("i1"), Some(&1));
        assert_eq!(locals.objects.get("o0"), Some(&attacker));
        assert_eq!(locals.objects.get("o1"), Some(&target));
        assert!(!pending_ran(&world, target));
    }

    /// 0x007A65F0 `CMP [ESI + 0x3d4], 0x1; SETZ`: only a command result of exactly 1, as the script set it, lets the shot go
    /// on; 0 or 2 answers -1 (0x007A6645). No hand's result is set here, so the shot that goes on has both hands at 0.
    #[test]
    fn shot_pending_0x007a6490_goes_on_only_for_a_command_result_of_one() {
        for (result, want) in [(1, true), (0, false), (2, false)] {
            let (mut world, mut scripts, attacker, target) =
                turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(result));
            let got = shot(&mut world, &mut scripts, attacker, target);
            assert!(pending_ran(&world, attacker));
            if want {
                let swing = got.unwrap();
                assert_eq!((swing.hands[0].result, swing.hands[1].result), (0, 0));
            } else {
                assert_eq!(got, Err(FAILED), "command result {result}");
            }
        }
    }

    /// The lunge's cone is `Vector3::AngleBetween`'s (0x004D4C90, the call at 0x007A8B89): the angle on the ground, neither
    /// vector's z read. A target standing well above the attacker is still straight ahead of it.
    #[test]
    fn the_lunges_cone_is_measured_on_the_ground() {
        let open = |_: Vec2| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        // Fixture: high enough that the way from the ring place to the striking point is steeper than the cone is wide.
        world.get_mut(target).unwrap().position.z = 3.0;
        let mut f = crate::world::game::human_spaces(&mut world);
        let at = f.world.get(attacker).unwrap().position;
        let spot = swing_lunge(&mut f, attacker, target, &open).unwrap().expect("a lunge");
        let way = crate::game::combat::melee_ring::striking_point(&f, target, at) - spot;
        let steep = Vec3::X.angle_between_unit_degrees(way.normalized());
        assert!(steep > LUNGE_CONE, "the fixture's way is {steep} degrees off the level");
    }

    /// The side attack's angle is `AngleBetweenUnitDegrees` (0x004D4BF0, the call at 0x007A630F) of the orientation as the
    /// creature holds it (+0x130) and the way: an angle in space. A creature whose orientation is pitched up 60 degrees
    /// toward a target dead ahead has it 60 degrees off, within 45 of a right angle.
    #[test]
    fn the_side_attacks_angle_is_in_space_from_the_orientation_as_held() {
        struct Ogre;
        impl crate::world::game::Data for Ogre {
            fn m2da_int(&self, table: i32, column: &str, _row: i32, _: &str) -> Option<i32> {
                (table == TABLE_APPEARANCE && column == "HasTurnAttacks").then_some(1)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let (mut world, _, attacker, target) = fight(1, 0);
        // The target at (2, 0) from the attacker at the origin.
        let wanted = |world: &mut World, orientation: Vec3| {
            world.get_mut(attacker).unwrap().orientation = orientation;
            let mut f = Functions::new(world);
            f.data = Some(&Ogre);
            turn_attack_wanted(&f, attacker, target)
        };
        assert!(!wanted(&mut world, Vec3::X), "dead ahead: a turn, not a side attack");
        let pitched = Quat::from_yaw_pitch_roll(-90.0, 60.0, 0.0).y_axis();
        assert!(
            (pitched.to_angle() + 90.0).abs() < 1e-3,
            "its bearing is still the target's"
        );
        assert!(wanted(&mut world, pitched), "60 degrees off in space");
    }

    /// The swing's lunge closes the gap to the attacker's ring place when it stands off it and faces the target (Swing
    /// 0x007A8A8E-0x007A8BA7): never at a place within 0.25 m, never facing away, never for a rooted attacker, and a ring with
    /// no room fails the swing −5. The lunge is the creature's until its command ends (EndShared clears +0xEA). Branches:
    /// 0x007A8B41 (0.25 m), 0x007A8B9C (30 degrees), 0x006A3C66 (DISABLE_MOVEMENT), 0x007A8B0C (−5).
    #[test]
    fn a_swing_lunges_to_its_ring_place_only_when_off_it_and_facing_the_target() {
        let open = |_: Vec2| Some(0.0);
        let (mut world, _, attacker, target) = fight(1, 0);
        // The target at (2, 0); the attacker 1.9 m off along -x, facing +x (the engine angle -90).
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        let mut f = crate::world::game::human_spaces(&mut world);
        let spot = swing_lunge(&mut f, attacker, target, &open).unwrap().expect("a lunge");
        assert!(
            (spot.x - 2.0).hypot(spot.y) < 2.0,
            "the place is on the target's ring: {spot:?}"
        );
        assert!(world.get(attacker).unwrap().creature.lunging);
        // Facing away: none.
        world.get_mut(attacker).unwrap().creature.lunging = false;
        world.get_mut(attacker).unwrap().set_facing(90.0);
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                &open
            ),
            Ok(None)
        );
        // Rooted: none.
        world.get_mut(attacker).unwrap().set_facing(-90.0);
        world.get_mut(attacker).unwrap().effects.push(EffectData {
            flags: FLAG_MOVEMENT_DISABLED,
            ..EffectData::default()
        });
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                &open
            ),
            Ok(None)
        );
        assert!(!world.get(attacker).unwrap().creature.lunging);
        // Standing on the place: none.
        world.get_mut(attacker).unwrap().effects.clear();
        world.get_mut(attacker).unwrap().position = spot;
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                &open
            ),
            Ok(None)
        );
        // No room on the ring.
        world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
        assert_eq!(
            swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                &|_| None
            ),
            Err(crate::game::swing::NO_SPACE)
        );
        // The command's end ends it.
        world.get_mut(attacker).unwrap().creature.lunging = true;
        let done = world.get_mut(attacker).unwrap().current.take().unwrap();
        world.end_shared_creature(attacker, &done);
        assert!(!world.get(attacker).unwrap().creature.lunging);
    }

    /// `StartRootMotionLunge` (0x006A3C50, 0x006A3C64 `TEST AL, 0x1; JNZ`): only bit 1 of the attacker's effects flags
    /// (`GetEffectsFlags` 0x00A64740, [`FLAG_MOVEMENT_DISABLED`]) stops the lunge, whatever other bits are with it; other bits
    /// alone leave it to start and the attacker lunging (+0x6A, `IsRootMotionLunging` 0x006A3CB0).
    #[test]
    fn start_root_motion_lunge_0x006a3c50_only_disabled_movement_stops_it() {
        let open = |_: Vec2| Some(0.0);
        let other = FLAG_MOVEMENT_DISABLED << 1;
        for (flags, lunges) in [
            (0, true),
            (other, true),
            (FLAG_MOVEMENT_DISABLED, false),
            (FLAG_MOVEMENT_DISABLED | other, false),
        ] {
            let (mut world, _, attacker, target) = fight(1, 0);
            world.get_mut(attacker).unwrap().position = Vec3::new(-1.9, 0.0, 0.0);
            world.get_mut(attacker).unwrap().set_facing(-90.0);
            world.get_mut(attacker).unwrap().effects.push(EffectData {
                flags,
                ..EffectData::default()
            });
            let got = swing_lunge(
                &mut crate::world::game::human_spaces(&mut world),
                attacker,
                target,
                &open,
            );
            assert_eq!(got.unwrap().is_some(), lunges, "flags {flags}");
            assert_eq!(world.get(attacker).unwrap().creature.lunging, lunges, "flags {flags}");
        }
    }

    /// SetAttackResult writes nothing for a creature with no command under way, or one whose command names no object
    /// (0x0065DE40: 0x0065DF25, 0x0065DF3B); a miss keeps no effect and leaves the hand's id as the last command's end left it
    /// (0x0065DFBA `CMP result, 0x3; JZ`).
    #[test]
    fn an_attack_result_is_kept_only_for_a_command_with_a_target() {
        let (mut world, mut scripts, attacker, target) = fight(1, RESULT_MISS);
        let done = world.get_mut(attacker).unwrap().current.take().unwrap();
        world.end_shared_creature(attacker, &done);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        let mut e = EventData::new(COMMAND_PENDING);
        e.objects = vec![attacker, target];
        let _ = f.run_on_object(attacker, e);
        assert_eq!(world.get(attacker).unwrap().creature.attack.hands, [Hand::RESET; 2]);
        // With the command under way the miss hand's id stays the reset's -1.
        let (mut world, mut scripts, attacker, target) = fight(1, RESULT_MISS);
        world.get_mut(attacker).unwrap().creature.attack.end_command();
        let swing = pending(&mut world, &mut scripts, attacker, target).unwrap();
        assert_eq!(swing.hands[1].effect, -1);
        assert!(swing.hands[0].effect > 0);
    }

    /// A large creature with turn attacks (apr_base `HasTurnAttacks`, the ogre's) strikes to the side at a target 45 to 135
    /// degrees off its facing, both ends taken, and turns to face one before or behind it (`AttackPrepare` 0x007A6150 at
    /// 0x007A62C4); a creature without them always turns. Branches: 0x007A62CB (`JZ`, no turn attacks), 0x007A6342 (`JNP`,
    /// |angle - 90| <= 45).
    #[test]
    fn only_a_creature_with_turn_attacks_strikes_to_the_side_and_only_at_a_side_target() {
        struct Ogre;
        impl crate::world::game::Data for Ogre {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == TABLE_APPEARANCE && column == "HasTurnAttacks").then_some(i32::from(row == 47))
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let (mut world, _, attacker, target) = fight(1, 0);
        // The target at (2, 0) from the attacker at the origin.
        world.get_mut(attacker).unwrap().appearance = 47;
        let wanted = |world: &mut World, facing: f32| {
            world.get_mut(attacker).unwrap().set_facing(facing);
            let mut f = Functions::new(world);
            f.data = Some(&Ogre);
            turn_attack_wanted(&f, attacker, target)
        };
        // Facing +y (0): the target is 90 degrees off; facing +x (-90): ahead; facing -x (90): behind.
        assert!(wanted(&mut world, 0.0));
        assert!(!wanted(&mut world, -90.0));
        assert!(!wanted(&mut world, 90.0));
        assert!(wanted(&mut world, -44.5), "45.5 degrees off: a side attack");
        assert!(!wanted(&mut world, -47.0), "43 degrees off: a turn");
        world.get_mut(attacker).unwrap().appearance = 1;
        assert!(!wanted(&mut world, 0.0), "no turn attacks");
    }

    /// A placeable at (5, 6, 7) whose model's crust nodes are `nodes`, in the model's order.
    fn placeable_with(nodes: Vec<(i32, Vec3)>) -> crate::world::Object {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let lever = world.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(5.0, 6.0, 7.0));
        let mut o = world.get(lever).unwrap().clone();
        o.creature.crust_nodes = nodes;
        o
    }

    /// `Object::FindCrustHookNode` (0x00547D20) answers the first node of the hook's array (`At(0)`, 0x00547D4B): with two
    /// nodes of hook 1, the first in the model's order is the one found.
    #[test]
    fn find_crust_hook_node_answers_the_first_node_of_the_hook() {
        let o = placeable_with(vec![(1, Vec3::new(1.0, 2.0, 3.0)), (1, Vec3::new(9.0, 9.0, 9.0))]);
        assert_eq!(placeable_strike_point(&o), Vec3::new(1.0, 2.0, 3.0));
    }

    /// `Object::FindCrustHookNode` (0x00547D20) answers null where the hook has no node (0x00547D57): with no crust nodes at
    /// all (the map null, 0x00547D28) the strike point is the placeable's place.
    #[test]
    fn find_crust_hook_node_answers_nothing_without_a_node_of_the_hook() {
        let o = placeable_with(Vec::new());
        assert_eq!(placeable_strike_point(&o), Vec3::new(5.0, 6.0, 7.0));
    }

    /// `Object::FindCrustHookNode` (0x00547D20) reads only the asked hook's slot (`FindSlot` 0x00562E00): nodes of other hooks,
    /// even ahead of it in the model's order, are never answered, and with only those the answer is none.
    #[test]
    fn find_crust_hook_node_never_answers_another_hooks_node() {
        let o = placeable_with(vec![(4, Vec3::new(9.0, 9.0, 9.0)), (1, Vec3::new(1.0, 2.0, 3.0))]);
        assert_eq!(placeable_strike_point(&o), Vec3::new(1.0, 2.0, 3.0));
        let o = placeable_with(vec![(4, Vec3::new(9.0, 9.0, 9.0)), (2, Vec3::new(8.0, 8.0, 8.0))]);
        assert_eq!(placeable_strike_point(&o), Vec3::new(5.0, 6.0, 7.0));
    }

    /// The current event stored on OBJECT_SELF as locals: ints 0 and 1 as "i0" and "i1", objects 0 and 1 as "o0" and "o1",
    /// the creator as "creator" and the type as "kind" (GetCurrentEvent 108, GetEventInteger 113, GetEventObject 117,
    /// GetEventCreator 109, GetEventType 111, SetLocalInt 64, SetLocalObject 73); then `tail`.
    fn pending_turn_recorder(tail: Vec<Op>) -> Arc<Script> {
        use crate::scripting::commands::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TYPE, SET_LOCAL_INT,
            SET_LOCAL_OBJECT,
        };
        let event = || Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        };
        let store = |ops: &mut Vec<Op>, name: &str, set: u16| {
            ops.push(Op::Const(Value::String(name.into())));
            ops.push(Op::SelfObject);
            ops.push(Op::Action { command: set, args: 3 });
        };
        let mut ops = Vec::new();
        for i in 0..2 {
            ops.push(Op::Const(Value::Int(i)));
            ops.push(event());
            ops.push(Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            });
            store(&mut ops, &format!("i{i}"), SET_LOCAL_INT);
            ops.push(Op::Const(Value::Int(i)));
            ops.push(event());
            ops.push(Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            });
            store(&mut ops, &format!("o{i}"), SET_LOCAL_OBJECT);
        }
        ops.push(event());
        ops.push(Op::Action {
            command: GET_EVENT_CREATOR,
            args: 1,
        });
        store(&mut ops, "creator", SET_LOCAL_OBJECT);
        ops.push(event());
        ops.push(Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        });
        store(&mut ops, "kind", SET_LOCAL_INT);
        ops.extend(tail);
        ops.push(Op::Retn);
        Arc::new(Script::assemble("owner_core", ops))
    }

    /// SetCommandResult(OBJECT_SELF, result) (716).
    fn command_result(result: i32) -> Vec<Op> {
        vec![
            Op::Const(Value::Int(result)),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::SET_COMMAND_RESULT,
                args: 2,
            },
        ]
    }

    /// An owner creature at the origin with the orientation vector +y (its right +x), whose script records COMMAND_PENDING
    /// and then runs `tail`; a creature target at `at`.
    fn turn_scene(at: Vec3, tail: Vec<Op>) -> (World, Table, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "owner", "owner", area, Vec3::ZERO);
        let target = world.add(ObjectType::Creature, "target", "target", area, at);
        let o = world.get_mut(owner).unwrap();
        o.script = "owner_core".into();
        o.orientation = Vec3::new(0.0, 1.0, 0.0);
        o.command_result = 0;
        let scripts = Table(HashMap::from([("owner_core".to_owned(), pending_turn_recorder(tail))]));
        (world, scripts, owner, target)
    }

    fn turn(world: &mut World, scripts: &mut Table, owner: u32, target: u32) -> Result<PendingTurn, i32> {
        let mut f = Functions::new(world);
        f.scripts = Some(scripts);
        attack_pending_turn(&mut f, owner, target)
    }

    /// Whether COMMAND_PENDING ran on `o`'s script (the recorder stores the event's type).
    fn pending_ran(world: &World, o: u32) -> bool {
        world.get(o).unwrap().locals.ints.contains_key("kind")
    }

    /// GetEventTarget(GetCurrentEvent()) stored on OBJECT_SELF as the local object "target" (126, SetLocalObject 73).
    fn record_target() -> Vec<Op> {
        vec![
            Op::Action {
                command: crate::scripting::commands::GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: crate::scripting::commands::GET_EVENT_TARGET,
                args: 1,
            },
            Op::Const(Value::String("target".into())),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::SET_LOCAL_OBJECT,
                args: 3,
            },
        ]
    }

    /// The swing's COMMAND_PENDING (`SignalAttackPending` 0x006A4000, from `Swing` 0x007A8949) of an attacker whose script
    /// records the event, 2 m from its creature target; the attacker's locals after.
    fn signalled() -> (Recorded, u32, u32) {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), record_target());
        let _ = pending(&mut world, &mut scripts, attacker, target);
        let locals = world.get(attacker).unwrap().locals.clone();
        (Recorded { locals }, attacker, target)
    }

    /// The attacker's locals as its script left them.
    struct Recorded {
        locals: crate::world::Locals,
    }

    /// 0x006A4063 `MOV [EAX + 0x20], 0x23`: the event is COMMAND_PENDING (35).
    #[test]
    fn signal_attack_pending_0x006a4000_raises_command_pending() {
        let (o, _, _) = signalled();
        assert_eq!(o.locals.ints.get("kind"), Some(&COMMAND_PENDING));
    }

    /// 0x006A40AD `CALL RunEventScript` (0x00698960): the event runs on the attacker's script inside the call, so what it
    /// writes is there as the call returns, and nothing is left queued for the dispatcher.
    #[test]
    fn signal_attack_pending_0x006a4000_runs_at_once_on_the_attackers_script() {
        let (mut world, mut scripts, attacker, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), Vec::new());
        let _ = pending(&mut world, &mut scripts, attacker, target);
        assert!(pending_ran(&world, attacker), "run inside the call");
        assert!(!pending_ran(&world, target), "the target's script is not the one run");
        let queued: Vec<i32> = world.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
        assert!(!queued.contains(&COMMAND_PENDING), "{queued:?}");
    }

    /// 0x006A405A `MOV [EAX + 0x24], ESI` (ESI the attacker's id, 0x006A402A): the event's creator is the attacker.
    #[test]
    fn signal_attack_pending_0x006a4000_creator_is_the_attacker() {
        let (o, attacker, _) = signalled();
        assert_eq!(o.locals.objects.get("creator"), Some(&attacker));
    }

    /// The event's target is left OBJECT_INVALID by its constructor (0x0069BB06), and `DeliverEventScript` (0x006985F0) gives
    /// an invalid target the object it runs on: the attacker, not the attacked.
    #[test]
    fn signal_attack_pending_0x006a4000_target_is_the_attacker() {
        let (o, attacker, target) = signalled();
        assert_eq!(o.locals.objects.get("target"), Some(&attacker));
        assert_ne!(o.locals.objects.get("target"), Some(&target));
    }

    /// 0x006A4078 `SetInteger(0, 1)` and 0x006A4085 `SetInteger(1, 1)`: ints 0 and 1 are both 1.
    #[test]
    fn signal_attack_pending_0x006a4000_ints_are_one_and_one() {
        let (o, _, _) = signalled();
        assert_eq!(o.locals.ints.get("i0"), Some(&1));
        assert_eq!(o.locals.ints.get("i1"), Some(&1));
    }

    /// 0x006A4091 `SetObject(0, attacker)` and 0x006A40A1 `SetObject(1, param_2)`: object 0 is the attacker, object 1 the
    /// target passed in.
    #[test]
    fn signal_attack_pending_0x006a4000_objects_are_attacker_then_target() {
        let (o, attacker, target) = signalled();
        assert_eq!(o.locals.objects.get("o0"), Some(&attacker));
        assert_eq!(o.locals.objects.get("o1"), Some(&target));
    }

    fn close(turned: PendingTurn, clip: i32, facing: f32) {
        assert_eq!(turned.clip, clip, "{turned:?}");
        assert!((turned.facing - facing).abs() < 1e-3, "{turned:?}, wanted {facing}");
    }

    /// 0x007A347B: an owner that is not a creature (slot +0x10 null) answers -3 and runs no event.
    #[test]
    fn a_pending_turn_of_an_owner_not_a_creature_is_minus_three_without_an_event() {
        let (mut world, mut scripts, _, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(target).unwrap().area;
        let post = world.add(ObjectType::Placeable, "post", "post", area, Vec3::ZERO);
        world.get_mut(post).unwrap().script = "owner_core".into();
        assert_eq!(turn(&mut world, &mut scripts, post, target), Err(-3));
        assert!(!pending_ran(&world, post));
        assert_eq!(turn(&mut world, &mut scripts, 9999, target), Err(-3), "no owner at all");
    }

    /// 0x007A34A1 (bit 4) and 0x007A34C6 (bit 2): an owner that may not swing or may not turn answers -8, before the target is
    /// looked up and before any event.
    #[test]
    fn a_pending_turn_of_an_owner_that_cannot_swing_or_turn_is_minus_eight_first() {
        for flags in [FLAG_SWING_DISABLED, FLAG_TURN_DISABLED] {
            let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
            world.get_mut(owner).unwrap().effects.push(EffectData {
                flags,
                ..EffectData::default()
            });
            assert_eq!(
                turn(&mut world, &mut scripts, owner, target),
                Err(crate::game::combat::ability::DISABLED)
            );
            world.destroy(target);
            assert_eq!(
                turn(&mut world, &mut scripts, owner, target),
                Err(crate::game::combat::ability::DISABLED),
                "the flags are tested before the target"
            );
            assert!(!pending_ran(&world, owner));
        }
    }

    /// 0x007A34E9: a target that is gone answers -7, and no event runs.
    #[test]
    fn a_pending_turn_at_a_target_gone_is_minus_seven_without_an_event() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        world.destroy(target);
        assert_eq!(turn(&mut world, &mut scripts, owner, target), Err(TARGET_DESTROYED));
        assert!(!pending_ran(&world, owner));
    }

    /// 0x007A353D-0x007A3590: COMMAND_PENDING (35) runs on the owner's script, its creator the owner, ints 1 and 1, objects the
    /// owner and the target.
    #[test]
    fn a_pending_turn_runs_command_pending_with_ints_one_one_and_owner_then_target() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        assert!(turn(&mut world, &mut scripts, owner, target).is_ok());
        let locals = &world.get(owner).unwrap().locals;
        assert_eq!(locals.ints.get("kind"), Some(&COMMAND_PENDING));
        assert_eq!(
            (locals.ints.get("i0"), locals.ints.get("i1")),
            (Some(&crate::game::commands::ATTACK), Some(&1))
        );
        assert_eq!(
            (locals.objects.get("o0"), locals.objects.get("o1")),
            (Some(&owner), Some(&target))
        );
        assert_eq!(locals.objects.get("creator"), Some(&owner));
    }

    /// 0x007A3595: after the event the command result (+0x3D4) must be 1, else -1. The function does not reset it, so a 1 left
    /// from before and not changed by the script passes.
    #[test]
    fn a_pending_turn_fails_minus_one_unless_the_command_result_is_one_and_never_resets_it() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(0));
        world.get_mut(owner).unwrap().command_result = 1;
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target),
            Err(FAILED),
            "the script answers 0"
        );
        assert!(pending_ran(&world, owner));
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), Vec::new());
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target),
            Err(FAILED),
            "0 left, none set"
        );
        world.get_mut(owner).unwrap().command_result = 1;
        assert!(
            turn(&mut world, &mut scripts, owner, target).is_ok(),
            "1 left, none set"
        );
        assert_eq!(world.get(owner).unwrap().command_result, 1);
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(2));
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target),
            Err(FAILED),
            "only 1 passes"
        );
    }

    /// 0x007A35BB, 0x007A35D1: the owner's place and orientation vector are read after the script has run, so a script that
    /// turns the owner turns the side it strikes to.
    #[test]
    fn a_pending_turn_reads_the_owner_as_its_script_left_it() {
        // SetFacing(OBJECT_SELF, 180, FALSE): the engine angle 180, facing -y, its right -x.
        let mut tail = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(180.0)),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::SET_FACING,
                args: 3,
            },
        ];
        tail.extend(command_result(1));
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), tail);
        let turned = turn(&mut world, &mut scripts, owner, target).unwrap();
        assert_eq!(
            turned.clip, PENDING_TURN_LEFT,
            "the target is on the right of +y but the left of -y"
        );
    }

    /// 0x007A3614-0x007A3650: a target on the owner's right (Dot3 of the direction and Cross(+0x130, UnitZ) over 0) picks 179
    /// and the facing ToAngle(Cross(UnitZ, d)), here 45 degrees for a target ahead and to the right.
    #[test]
    fn a_pending_turn_at_a_target_on_the_right_plays_179_and_faces_up_cross_the_direction() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 2.0, 0.0), command_result(1));
        let turned = turn(&mut world, &mut scripts, owner, target).unwrap();
        close(turned, PENDING_TURN_RIGHT, 45.0);
        // Cross(UnitZ, d) is d turned a quarter counter-clockwise: (-k, k), whose ToAngle atan2(k, k) is 45.
        let k = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(turned.facing, Vec3::Z.cross(Vec3::new(k, k, 0.0)).to_angle());
    }

    /// 0x007A363B: a target on the left (the Dot3 under 0) picks 180 and the facing ToAngle(Cross(d, UnitZ)), here -45 degrees
    /// for a target ahead and to the left.
    #[test]
    fn a_pending_turn_at_a_target_on_the_left_plays_180_and_faces_the_direction_cross_up() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(-2.0, 2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            -45.0,
        );
        // Behind and to the left: d (-k, -k), Cross(d, UnitZ) (-k, k), 45 degrees.
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(-2.0, -2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            45.0,
        );
    }

    /// 0x004EE570: the facing is ToAngle's atan2(-x, y) of the perpendicular in degrees, not atan2(-x, -y): a target straight to
    /// the right turns to 0 (+y), not 180; one behind and to the right, d (k, -k) and Cross(UnitZ, d) (k, k), to -45, not -135.
    #[test]
    fn a_pending_turns_facing_is_to_angle_atan2_of_minus_x_and_y() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_RIGHT,
            0.0,
        );
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, -2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_RIGHT,
            -45.0,
        );
    }

    /// 0x007A361F `TEST AH, 0x5; JP`: a Dot3 of exactly 0, a target straight ahead, is not over 0 and picks 180, the facing
    /// ToAngle(Cross((0, 1, 0), UnitZ)) = ToAngle((1, 0, 0)) = -90.
    #[test]
    fn a_pending_turn_at_a_target_straight_ahead_plays_180() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(0.0, 2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            -90.0,
        );
    }

    /// 0x007A35FC `Vector3::Normalized` (0x00451A30): a strike point on the owner's place gives the direction (1, 0, 0), not
    /// none, which is on the right of +y: 179, the facing ToAngle((0, 1, 0)) = 0.
    #[test]
    fn a_pending_turn_at_a_strike_point_on_the_owner_takes_the_direction_plus_x() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(0.0, 0.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_RIGHT,
            0.0,
        );
        // Facing -x, the right is (0, 1, 0) and (1, 0, 0) is straight behind: a Dot3 of 0, so 180.
        world.get_mut(owner).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        world.get_mut(owner).unwrap().command_result = 1;
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target).unwrap().clip,
            PENDING_TURN_LEFT
        );
    }

    /// 0x007A35DD: the right is Cross(+0x130, UnitZ) of the raw vector: an upright one has none, so the Dot3 is 0 and the clip
    /// 180 even for a target to the side; a long or tilted vector keeps its side.
    #[test]
    fn a_pending_turn_of_an_owner_with_an_upright_orientation_plays_180() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 2.0, 0.0), command_result(1));
        world.get_mut(owner).unwrap().orientation = Vec3::new(0.0, 0.0, 1.0);
        // d (k, k) on the right of +y, but no right: Cross(d, UnitZ) (k, -k), ToAngle -135.
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            -135.0,
        );
        world.get_mut(owner).unwrap().orientation = Vec3::new(0.0, 3.0, 0.5);
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target).unwrap().clip,
            PENDING_TURN_RIGHT
        );
    }

    /// 0x007A35C9 (the target's slot 0x74, its strike point): a placeable is struck at its crust hook 1, not its place, so a
    /// door placed on the right whose hook is on the left is turned to on the left.
    #[test]
    fn a_pending_turn_aims_at_the_targets_strike_point_not_its_place() {
        let (mut world, mut scripts, owner, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(owner).unwrap().area;
        let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(door).unwrap().creature.crust_nodes = vec![(1, Vec3::new(-2.0, 2.0, 0.0))];
        close(
            turn(&mut world, &mut scripts, owner, door).unwrap(),
            PENDING_TURN_LEFT,
            -45.0,
        );
    }

    /// 0x007A36B7: the turn's sub-action 37 takes float 1 from the float 0.25 at 0x00AFF3E8; its int 0 is the clip, 0xB3 for the
    /// right and 0xB4 for the left (0x007A3629, 0x007A363B).
    #[test]
    fn a_pending_turns_sub_action_rows_and_share_are_the_exes() {
        assert_eq!(PENDING_TURN_BLEND, 0.25);
        assert_eq!((PENDING_TURN_RIGHT, PENDING_TURN_LEFT), (179, 180));
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use super::{Hand, LEFT_SWING, Swing, attack_impact, impact_hand, swing_is_main_hand};
    use crate::math::Vec3;
    use crate::scripting::commands::{ADD_TACTIC_PRESET_ID, ENGINE_APPLY_EFFECT_ON_OBJECT, SET_TACTIC_PRESET_ID};
    use crate::test_support::{call, creature, set_health, world};
    use crate::{
        game::{
            combat::{
                attack::{
                    APPEARANCE_RADIUS, FAILED, TURN_DISABLED, TurnRun, attack_end, per_space_of, ranged_range,
                    swing_run_failure, turn_toward_run,
                },
                melee_ring::melee_ring_spot,
            },
            commands::{CommandData, SUCCESSFUL},
            items::{ItemData, ItemTemplate},
            swing::aim_wait_failure,
        },
        scripting::{functions::Functions, value::OBJECT_INVALID},
        world::{ObjectType, World, game::Data},
    };

    /// apr_base (2): appearance 1 a humanoid (`CombatModelTree` naming combat_humanoid), 2 a beast, 3 a humanoid of `PerSpace` 0,
    /// 4 a humanoid whose `DefaultEffectFlags` are `flags`; bitm_base (6): base item 10 a bow (Type 6, Range 45), 11 a bow with no
    /// Range, 12 a staff (5), 13 a sword (2).
    struct Tables {
        flags: i32,
    }

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (6, "Type", 10 | 11) => Some(6),
                (6, "Type", 12) => Some(5),
                (6, "Type", 13) => Some(2),
                (2, "DefaultEffectFlags", 4) => Some(self.flags),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (6, "Range", 10) => Some(45.0),
                (2, "PerSpace", 3) => Some(0.0),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 2 && column == "CombatModelTree")
                .then(|| if row == 2 { "combat_beast" } else { "combat_humanoid" }.into())
        }
    }

    const PLAIN: Tables = Tables { flags: 0 };

    /// A creature of `appearance` holding an item of `base_item` in its main hand (none for none), alive.
    fn armed(w: &mut World, area: u32, appearance: i32, base_item: Option<i32>) -> u32 {
        let c = creature(w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().appearance = appearance;
        set_health(w, c, 10.0);
        if let Some(base_item) = base_item {
            let item = w.add(
                ObjectType::Item,
                "i",
                "i",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            w.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate {
                base_item,
                stack: 1,
                ..Default::default()
            }));
            w.get_mut(c).unwrap().equipped.insert(0, item);
        }
        c
    }

    fn range(w: &mut World, data: Option<&dyn Data>, c: u32) -> Option<f32> {
        let mut f = Functions::new(w);
        f.data = data;
        ranged_range(&f, c)
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0) as `Commands::AttackStart` asks it (0x0074304B): a humanoid (0x006A2ADE) with a
    /// main-hand item (0x006A2AF6) of Type 6 (0x006A2B26) or 5 (0x006A2B37) is ranged; a beast holding a bow, a sword's wielder, an
    /// empty hand and a world with no tables (`g_rules` null, 0x006A2B04) are not. The range is the bow's `Range`, 65505 where it
    /// has none (0x0074305D, the float at 0x00B07ECC; 0x0074307E with the item), capped at 60.
    #[test]
    fn has_ranged_weapon_is_a_humanoid_with_a_bow_or_staff() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let beast = armed(&mut w, area, 2, Some(10));
        let bare = armed(&mut w, area, 1, Some(11));
        let staff = armed(&mut w, area, 1, Some(12));
        let sword = armed(&mut w, area, 1, Some(13));
        let empty = armed(&mut w, area, 1, None);
        let got: Vec<Option<f32>> = [bow, beast, bare, staff, sword, empty]
            .iter()
            .map(|&c| range(&mut w, Some(&PLAIN), c))
            .collect();
        assert_eq!(got, [Some(45.0), None, Some(60.0), Some(60.0), None, None]);
        assert_eq!(range(&mut w, None, bow), None);
    }

    /// `has_ranged_weapon` of `c` over `data`.
    fn ranged(w: &mut World, data: Option<&dyn Data>, c: u32) -> bool {
        let mut f = Functions::new(w);
        f.data = data;
        crate::game::combat::attack::has_ranged_weapon(&f, c)
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a creature that is no humanoid (`ForScript_IsHumanoid` 0x006A25A0 false, its
    /// CombatModelTree not combat_humanoid; 0x006A2ADE taken) has none, a bow or a staff in its main hand too.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_not_a_humanoid_has_none() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 2, Some(10));
        let staff = armed(&mut w, area, 2, Some(12));
        assert!(!ranged(&mut w, Some(&PLAIN), bow));
        assert!(!ranged(&mut w, Some(&PLAIN), staff));
    }

    /// apr_base's CombatModelTree by row, nothing else: the cells `CAppearance::IsCombatHumanoid` (0x0069F030) reads.
    struct CombatTrees(&'static [(i32, &'static str)]);

    impl Data for CombatTrees {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::TABLE_APPEARANCE && column == "CombatModelTree")
                .then(|| self.0.iter().find(|(r, _)| *r == row).map(|(_, name)| name.to_string()))
                .flatten()
        }
    }

    /// Rows: 1 a humanoid, 2 the same name with capitals, 3 a dragon, 4 an empty cell; 5 has no cell.
    const COMBAT_TREES: CombatTrees = CombatTrees(&[
        (1, "combat_humanoid.anb"),
        (2, "Combat_Humanoid.anb"),
        (3, "c_dragona_cbt.anb"),
        (4, ""),
    ]);

    /// `ForScript_IsHumanoid` (0x006A25A0) of a creature of `appearance`, over `data`.
    fn is_humanoid(data: Option<&dyn Data>, appearance: i32) -> bool {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().appearance = appearance;
        let mut f = Functions::new(&mut w);
        f.data = data;
        super::combat_humanoid(&f, c)
    }

    /// `ForScript_IsHumanoid` (0x006A25A0): a creature whose row's CombatModelTree contains "combat_humanoid" is a humanoid
    /// (`wstring::find` at 0x0069F0B7 not -1).
    #[test]
    fn for_script_is_humanoid_0x006a25a0_combat_humanoid_tree_is_a_humanoid() {
        assert!(is_humanoid(Some(&COMBAT_TREES), 1));
    }

    /// `ForScript_IsHumanoid` (0x006A25A0): the search matches case (`wstring::find` at 0x0069F0B7): "Combat_Humanoid" is none.
    #[test]
    fn for_script_is_humanoid_0x006a25a0_the_name_is_matched_with_its_case() {
        assert!(!is_humanoid(Some(&COMBAT_TREES), 2));
    }

    /// `ForScript_IsHumanoid` (0x006A25A0): another tree (a dragon's), an empty cell, or no cell at all (`GetString` false,
    /// 0x0069F097, the answer left 0) is no humanoid.
    #[test]
    fn for_script_is_humanoid_0x006a25a0_another_tree_or_no_cell_is_none() {
        for row in [3, 4, 5] {
            assert!(!is_humanoid(Some(&COMBAT_TREES), row), "row {row}");
        }
    }

    /// `ForScript_IsHumanoid` (0x006A25A0): with no rules tables (`g_rules` null, 0x0069F07D) nothing is a humanoid.
    #[test]
    fn for_script_is_humanoid_0x006a25a0_no_tables_is_none() {
        assert!(!is_humanoid(None, 1));
    }

    /// `ForScript_IsHumanoid` (0x006A25A0): the row read is the creature's appearance as it stands (+0x7B0's +0x58, 0x006A25AC),
    /// so a change of it changes the answer, both ways.
    #[test]
    fn for_script_is_humanoid_0x006a25a0_reads_the_appearance_as_it_stands() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut answers = Vec::new();
        for appearance in [1, 3, 1] {
            w.get_mut(c).unwrap().appearance = appearance;
            let mut f = Functions::new(&mut w);
            f.data = Some(&COMBAT_TREES);
            answers.push(super::combat_humanoid(&f, c));
        }
        assert_eq!(answers, [true, false, true]);
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a humanoid with nothing in its main hand (`ItemIn(0)` null, 0x006A2AF6) has none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_an_empty_main_hand_has_none() {
        let (mut w, area) = world();
        let empty = armed(&mut w, area, 1, None);
        assert!(!ranged(&mut w, Some(&PLAIN), empty));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a humanoid whose main-hand item is of bitm_base Type 6 (a bow or crossbow,
    /// 0x006A2B23) or 5 (a staff, 0x006A2B2F) has one, a Range cell or none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_a_bow_or_a_staff_is_ranged() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let bare_bow = armed(&mut w, area, 1, Some(11));
        let staff = armed(&mut w, area, 1, Some(12));
        for c in [bow, bare_bow, staff] {
            assert!(ranged(&mut w, Some(&PLAIN), c), "{c}");
        }
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): any other Type (a sword's 2), or an item whose row has no Type cell (the result
    /// zeroed at 0x006A2B00 before `CRules::GetInt` and kept, so 0), has none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_another_or_no_type_is_not_ranged() {
        let (mut w, area) = world();
        let sword = armed(&mut w, area, 1, Some(13));
        let untyped = armed(&mut w, area, 1, Some(99));
        assert!(!ranged(&mut w, Some(&PLAIN), sword));
        assert!(!ranged(&mut w, Some(&PLAIN), untyped));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0) asks the main hand alone (`ItemIn` with slot 0, `PUSH EDI` at 0x006A2AEB): a bow
    /// held in the off hand only gives none; the same bow moved to the main hand gives one.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_asks_the_main_hand_only() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(10));
        let bow = w
            .get_mut(c)
            .unwrap()
            .equipped
            .remove(&crate::game::items::SLOT_MAIN)
            .unwrap();
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, bow);
        assert!(!ranged(&mut w, Some(&PLAIN), c));
        let bow = w
            .get_mut(c)
            .unwrap()
            .equipped
            .remove(&crate::game::items::SLOT_OFFHAND)
            .unwrap();
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
        assert!(ranged(&mut w, Some(&PLAIN), c));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): with no rules tables (`g_rules` 0x00C1D090 null, 0x006A2B04 taken) a humanoid
    /// holding a bow has none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_with_no_tables_has_none() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        assert!(!ranged(&mut w, None, bow));
    }

    /// `ranged_sight_offset` of `c` over the plain tables.
    fn sight_offset(w: &mut World, c: u32) -> f32 {
        let mut f = Functions::new(w);
        f.data = Some(&PLAIN);
        super::ranged_sight_offset(&f, c)
    }

    /// `c`'s weapons drawn in both hands (`CCCombatData::SetWeaponsDrawn` 0x007C33D0).
    fn draw(w: &mut World, c: u32) {
        crate::world::creature::set_weapons_drawn(w.get_mut(c).unwrap(), true, crate::world::creature::DrawnHand::Both);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn and a main-hand item of base type 6 (a bow) give 0.35,
    /// the float at 0x00B225D8 (0x007C36AD-0x007C36BF).
    #[test]
    fn ranged_sight_offset_0x007c3680_a_drawn_bow_gives_0_35() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(10));
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.35);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn and a main-hand item of base type 5 (a staff) give 0.5,
    /// the float at 0x00AE7104 (0x007C36C2-0x007C36CD).
    #[test]
    fn ranged_sight_offset_0x007c3680_a_drawn_staff_gives_0_5() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(12));
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.5);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons not drawn (`WeaponsDrawn` 0x007C34C0 false, 0x007C368D taken)
    /// give the 0 stored at 0x007C3683, a bow or a staff in the main hand too.
    #[test]
    fn ranged_sight_offset_0x007c3680_sheathed_gives_0() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let staff = armed(&mut w, area, 1, Some(12));
        assert_eq!(sight_offset(&mut w, bow), 0.0);
        assert_eq!(sight_offset(&mut w, staff), 0.0);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn with an empty main hand give 0 (0x007C36A4).
    #[test]
    fn ranged_sight_offset_0x007c3680_an_empty_main_hand_gives_0() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, None);
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.0);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680): weapons drawn with a main-hand item of another base type (a sword's 2)
    /// give 0 (0x007C36C5).
    #[test]
    fn ranged_sight_offset_0x007c3680_another_type_gives_0() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(13));
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.0);
    }

    /// `CCCombatData::RangedSightOffset` (0x007C3680) reads the main hand of the active weapon set (`ItemIn(0)` at 0x007C369D,
    /// set -1, which `Equipment::GetItemAt` 0x00797C00 makes the active one): a bow in the inactive set's main hand gives 0,
    /// and the active set's sword is the one read.
    #[test]
    fn ranged_sight_offset_0x007c3680_reads_the_active_set() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(13));
        let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: 10,
            stack: 1,
            ..Default::default()
        }));
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_MAIN), bow);
        draw(&mut w, c);
        assert_eq!(sight_offset(&mut w, c), 0.0);
    }

    /// For `Commands::AttackStart`: apr_base (2) every row a humanoid, `PerSpace` 0.35 for row 1, 0.45 for row 5, 0.25 for row 6;
    /// bitm_base (6) base item 10 a bow (Type 6) of Range `range`, 11 a bow with no Range, 13 a sword (Type 2).
    struct Kit {
        range: f32,
    }

    impl Data for Kit {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (6, "Type", 10 | 11) => Some(6),
                (6, "Type", 13) => Some(2),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (6, "Range", 10) => Some(self.range),
                (2, "PerSpace", 1) => Some(0.35),
                (2, "PerSpace", 5) => Some(0.45),
                (2, "PerSpace", 6) => Some(0.25),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
            (table == 2 && column == "CombatModelTree").then(|| "combat_humanoid".into())
        }
    }

    const KIT: Kit = Kit { range: 45.0 };

    /// `attack_start` over `data` of `attacker`'s attack at `target`, the command `command`.
    fn start_with(
        w: &mut World,
        data: &dyn Data,
        attacker: u32,
        target: u32,
        command: &CommandData,
    ) -> Option<crate::game::swing::AttackState> {
        let mut f = Functions::new(w);
        f.data = Some(data);
        crate::game::swing::attack_start(&f, attacker, target, command, 0.0)
    }

    /// `Commands::AttackStart` (0x00742FD0): an attacker that is no creature (the vslot +0x10 cast null, `JZ` at 0x00743006)
    /// starts nothing.
    #[test]
    fn attack_start_0x00742fd0_starts_nothing_for_an_attacker_that_is_no_creature() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        assert!(start_with(&mut w, &KIT, chest, foe, &CommandData::default()).is_none());
    }

    /// `Commands::AttackStart` (0x00742FD0): a target id naming no object (`GetObjectById` null, `JZ` at 0x0074302C) starts
    /// nothing; one naming an object that is no creature starts the attack.
    #[test]
    fn attack_start_0x00742fd0_starts_nothing_for_a_target_naming_no_object() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        assert!(start_with(&mut w, &KIT, me, 9999, &CommandData::default()).is_none());
        assert!(start_with(&mut w, &KIT, me, OBJECT_INVALID, &CommandData::default()).is_none());
        assert!(start_with(&mut w, &KIT, me, chest, &CommandData::default()).is_some());
    }

    /// `Commands::AttackStart` (0x00742FD0) answers 1 (0x0074326E) for a creature at an object: the attack is under way, the
    /// command's own, none of its steps begun.
    #[test]
    fn attack_start_0x00742fd0_starts_the_attack_for_a_creature_at_an_object() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let foe = armed(&mut w, area, 5, None);
        let command = CommandData {
            id: 7,
            ..CommandData::default()
        };
        let state = start_with(&mut w, &KIT, me, foe, &command).expect("the attack starts");
        assert_eq!((state.command, state.target), (7, foe));
        assert!(!state.turning && state.prepared.is_none() && state.swing.is_none());
    }

    /// `Commands::AttackStart` (0x00742FD0) writes the target at the creature's combat data +4 (0x00743038), before any
    /// sub-action and whether it lives or not; a target naming no object, or an attacker that is no creature, writes nothing.
    #[test]
    fn attack_start_0x00742fd0_writes_the_attack_target_alive_or_dead() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let foe = armed(&mut w, area, 5, None);
        set_health(&mut w, foe, 0.0);
        let attack = |target: u32| CommandData {
            kind: crate::game::commands::ATTACK,
            objects: vec![target],
            ..CommandData::default()
        };
        w.add_command(me, attack(foe));
        w.start_next(me);
        assert_eq!(w.get(me).unwrap().creature.attack_target, Some(foe));
        let other = armed(&mut w, area, 1, Some(13));
        w.add_command(other, attack(9999));
        w.start_next(other);
        assert_eq!(w.get(other).unwrap().creature.attack_target, None);
    }

    /// `Commands::AttackStart` (0x00742FD0): `HasRangedWeapon` (0x006A2AD0 at 0x0074304B) chooses sub-action 15, the ranged
    /// approach, for a bow, and 4, the melee one, for a sword or an empty hand (0x00743057).
    #[test]
    fn attack_start_0x00742fd0_chooses_ranged_for_a_bow_and_melee_otherwise() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let bow = armed(&mut w, area, 1, Some(10));
        let sword = armed(&mut w, area, 1, Some(13));
        let bare = armed(&mut w, area, 1, None);
        let ranged = |w: &mut World, c: u32| start_with(w, &KIT, c, foe, &CommandData::default()).unwrap().ranged;
        assert_eq!(ranged(&mut w, bow), Some(45.0));
        assert_eq!(ranged(&mut w, sword), None);
        assert_eq!(ranged(&mut w, bare), None);
    }

    /// `Commands::AttackStart` (0x00742FD0): the approach is chosen once (0x00743057), and the choice is what sub-action 0x32
    /// keeps in its int 1 (0x0074323B) for `AttackPrepare`: a bow put away under the command leaves the ranged approach and
    /// its range, a bow taken up leaves the melee one.
    #[test]
    fn attack_start_0x00742fd0_chooses_the_approach_once() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(10));
        let foe = armed(&mut w, area, 5, None);
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        let bow = w.get_mut(me).unwrap().equipped.remove(&0).unwrap();
        assert_eq!((state.ranged, range(&mut w, Some(&KIT), me)), (Some(45.0), None));
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        w.get_mut(me).unwrap().equipped.insert(0, bow);
        assert_eq!((state.ranged, range(&mut w, Some(&KIT), me)), (None, Some(45.0)));
    }

    /// `Commands::AttackStart` (0x00742FD0): the ranged approach's float 0 is the bow's `Range` (`CRules::GetFloat` at
    /// 0x0074309D), 65505 where it has none (0x0074305D), through `ClampReach60` (0x0069F330): at or over 60 it is 60.
    #[test]
    fn attack_start_0x00742fd0_ranged_range_is_the_bows_capped_at_60() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let bow = armed(&mut w, area, 1, Some(10));
        let no_range = armed(&mut w, area, 1, Some(11));
        let mut ranged = |data: &Kit, c: u32| {
            start_with(&mut w, data, c, foe, &CommandData::default())
                .unwrap()
                .ranged
        };
        assert_eq!(ranged(&Kit { range: 59.5 }, bow), Some(59.5));
        assert_eq!(ranged(&Kit { range: 60.0 }, bow), Some(super::RANGED_CAP));
        assert_eq!(ranged(&Kit { range: 75.0 }, bow), Some(super::RANGED_CAP));
        assert_eq!(ranged(&KIT, no_range), Some(super::RANGED_CAP));
    }

    /// `Commands::AttackStart` (0x00742FD0): the ranged approach's float 1 is `CCObject::PersonalSpaces` (0x00695320 at
    /// 0x007430B7), the attacker's and the target's together (0 for a target that is no creature), taken at the start: an
    /// appearance changed under the command does not change it.
    #[test]
    fn attack_start_0x00742fd0_ranged_spaces_are_both_taken_at_the_start() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(10));
        let foe = armed(&mut w, area, 5, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        assert!((state.spaces - 0.8).abs() < 1e-6, "{}", state.spaces);
        w.get_mut(me).unwrap().appearance = 6;
        w.get_mut(foe).unwrap().appearance = 6;
        assert!((state.spaces - 0.8).abs() < 1e-6, "{}", state.spaces);
        let state = start_with(&mut w, &KIT, me, chest, &CommandData::default()).unwrap();
        assert_eq!(state.spaces, 0.25);
    }

    /// `Commands::AttackStart` (0x00742FD0): the melee approach's float 3 is the attacker's own `PersonalSpace` (slot 0x9C at
    /// 0x007431AB), not the target's, taken at the start.
    #[test]
    fn attack_start_0x00742fd0_melee_space_is_the_attackers_own() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let foe = armed(&mut w, area, 5, None);
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        assert_eq!(state.spaces, 0.35);
        w.get_mut(me).unwrap().appearance = 6;
        assert_eq!(state.spaces, 0.35);
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        assert_eq!(state.spaces, 0.25);
    }

    /// `Commands::AttackStart` (0x00742FD0): either approach's float 5 is the command's float 5 (0x00743137, 0x007431DC), the
    /// approach's timeout; a command with none has none.
    #[test]
    fn attack_start_0x00742fd0_the_timeout_is_the_commands_float_5() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let bow = armed(&mut w, area, 1, Some(10));
        let sword = armed(&mut w, area, 1, Some(13));
        let timed = CommandData {
            floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, 2.5],
            ..CommandData::default()
        };
        for c in [bow, sword] {
            let state = start_with(&mut w, &KIT, c, foe, &timed).unwrap();
            assert_eq!(state.approach.timeout, Some(2.5));
            let state = start_with(&mut w, &KIT, c, foe, &CommandData::default()).unwrap();
            assert_eq!(state.approach.timeout, None);
        }
    }

    /// apr_base (2) of `PerSpace` alone: row 5 0.45, row 3 0, no other row a cell.
    struct Spaces;

    impl Data for Spaces {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (2, "PerSpace", 5) => Some(0.45),
                (2, "PerSpace", 3) => Some(0.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `CCCreature::PersonalSpace` (0x006A21A0, the record there: 0x006A21A8 not taken, `FLD [EAX + 0x60]` at 0x006A21AA) is the
    /// radius `SizeFromAprBase` (0x00748A40) stored through `SetRadius` (0x007484A7): apr_base's `PerSpace` as the cell holds it,
    /// a found 0 kept as 0.
    #[test]
    fn personal_space_0x006a21a0_is_the_per_space_cell_as_stored() {
        assert_eq!(per_space_of(Some(&Spaces), 5), 0.45);
        assert_eq!(per_space_of(Some(&Spaces), 3), 0.0);
        assert_eq!(per_space_of(Some(&PLAIN), 3), 0.0);
    }

    /// `CCCreature::PersonalSpace` (0x006A21A0): where the row has no `PerSpace` cell, or there are no tables, the record keeps
    /// its preset (`SizeFromAprBase` 0x00748A40), [`APPEARANCE_RADIUS`].
    #[test]
    fn personal_space_0x006a21a0_with_no_cell_is_the_preset() {
        assert_eq!(per_space_of(Some(&Spaces), 1), APPEARANCE_RADIUS);
        assert_eq!(per_space_of(Some(&PLAIN), 1), APPEARANCE_RADIUS);
        assert_eq!(per_space_of(None, 5), APPEARANCE_RADIUS);
    }

    /// `CCCreature::PersonalSpace` (0x006A21A0) asked of a creature (slot 0x9C) reads its own appearance's row: two creatures of
    /// different appearances in one world answer their own rows' radii.
    #[test]
    fn personal_space_0x006a21a0_reads_the_creatures_own_appearance() {
        let (mut w, area) = world();
        let wide = armed(&mut w, area, 5, None);
        let plain = armed(&mut w, area, 1, None);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Spaces);
        assert_eq!(crate::game::combat::attack::per_space(&f, wide), 0.45);
        assert_eq!(crate::game::combat::attack::per_space(&f, plain), APPEARANCE_RADIUS);
    }

    /// `CSSubActionHandler::TurnToward` (0x007A51F0), each run: a way of no length is done (0x007A522A); within 1.0 degree (the
    /// float at 0x00B596AC; 0x007A52C6 at the first run, 0x007A52D3, and 0x007A53F8 later) done; over it the effects' bit 2 fails
    /// -8 (0x007A52F5, 0x007A5301) on every run, else it turns on. The way is the caller's each run (0x007A5345, `SetDesiredFacing`
    /// and `SetMoveTarget` again), so a target that moves is followed. Its first-run flag (0x007A52C0) changes no answer; the
    /// object that is no creature (0x007A531C, 0x007A543D) and the step of one not drawn (0x007A534E) are the host's.
    #[test]
    fn turn_toward_is_done_within_a_degree_and_fails_disabled_over_it() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        let disabled = Tables { flags: 2 };
        let run = |w: &mut World, c: u32, facing: f32, way: Vec3| {
            let mut f = Functions::new(w);
            f.data = Some(&disabled);
            turn_toward_run(&mut f, c, way, facing)
        };
        let ahead = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(run(&mut w, me, -1.0, ahead), TurnRun::Done);
        assert_eq!(run(&mut w, me, -1.5, ahead), TurnRun::Turning);
        assert_eq!(run(&mut w, me, 90.0, Vec3::ZERO), TurnRun::Done);
        assert_eq!(run(&mut w, held, -0.5, ahead), TurnRun::Done);
        assert_eq!(run(&mut w, held, -1.5, ahead), TurnRun::Disabled);
        // The target moved round to the left: the same facing is now off by 90 degrees.
        assert_eq!(run(&mut w, me, 0.0, Vec3::new(-1.0, 0.0, 0.0)), TurnRun::Turning);
        assert_eq!(TURN_DISABLED, -8);
    }

    /// `turn_goal` of `owner` toward `target` over the plain tables.
    fn goal_of(w: &mut World, owner: u32, target: u32) -> Option<Vec3> {
        let mut f = Functions::new(w);
        f.data = Some(&PLAIN);
        crate::game::combat::attack::turn_goal(&f, owner, target)
    }

    /// A placeable at (5, 6, 7) whose crust hook 1 is at (1, 2, 3): its strike point is not its place.
    fn hooked(w: &mut World, area: u32) -> u32 {
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 6.0, 7.0));
        w.get_mut(p).unwrap().creature.crust_nodes = vec![(1, Vec3::new(1.0, 2.0, 3.0))];
        p
    }

    /// `CSSubActionHandler::TurnToObject` (0x007A69E0): an owner that is no creature (slot +0x10 null, 0x007A6A01) has no goal,
    /// the -1 at 0x007A6AE0.
    #[test]
    fn turn_to_object_0x007a69e0_an_owner_not_a_creature_has_no_goal() {
        let (mut w, area) = world();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let target = armed(&mut w, area, 1, None);
        assert_eq!(goal_of(&mut w, chest, target), None);
    }

    /// 0x007A6A16 (`CMP EAX, 0x1; JZ 0x007a6ae0`): a dead owner has no goal (-1).
    #[test]
    fn turn_to_object_0x007a69e0_a_dead_owner_has_no_goal() {
        let (mut w, area) = world();
        let owner = armed(&mut w, area, 1, Some(10));
        let target = hooked(&mut w, area);
        set_health(&mut w, owner, 0.0);
        assert_eq!(goal_of(&mut w, owner, target), None);
    }

    /// 0x007A6A44 (`TEST EDI, EDI; JZ 0x007a6ae0`): a target that is no object has no goal (-1).
    #[test]
    fn turn_to_object_0x007a69e0_a_target_gone_has_no_goal() {
        let (mut w, area) = world();
        let owner = armed(&mut w, area, 1, Some(10));
        assert_eq!(goal_of(&mut w, owner, OBJECT_INVALID), None);
    }

    /// 0x007A6A76 `JNZ 0x007a6a97`: an owner with a ranged weapon (a bow, or a staff) turns toward the target's position
    /// (+0x120, 0x007A6A4A), not its strike point.
    #[test]
    fn turn_to_object_0x007a69e0_a_ranged_owner_turns_to_the_targets_position() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let staff = armed(&mut w, area, 1, Some(12));
        let target = hooked(&mut w, area);
        assert_eq!(goal_of(&mut w, bow, target), Some(Vec3::new(5.0, 6.0, 7.0)));
        assert_eq!(goal_of(&mut w, staff, target), Some(Vec3::new(5.0, 6.0, 7.0)));
    }

    /// 0x007A6A78..0x007A6A8B: an owner with no ranged weapon (a sword, an empty hand, a bow held by a beast, which
    /// `HasRangedWeapon` does not count) turns toward the target's strike point (slot +0x74): the placeable's crust hook.
    #[test]
    fn turn_to_object_0x007a69e0_a_melee_owner_turns_to_the_strike_point() {
        let (mut w, area) = world();
        let sword = armed(&mut w, area, 1, Some(13));
        let empty = armed(&mut w, area, 1, None);
        let beast = armed(&mut w, area, 2, Some(10));
        let target = hooked(&mut w, area);
        for owner in [sword, empty, beast] {
            assert_eq!(
                goal_of(&mut w, owner, target),
                Some(Vec3::new(1.0, 2.0, 3.0)),
                "{owner}"
            );
        }
    }

    /// 0x007A6AAC `SUBPS` then 0x007A6AB5 `Vector3::Normalized`: the way handed to `TurnToward` is the goal less the owner's
    /// place, made unit, its z kept.
    #[test]
    fn turn_to_object_0x007a69e0_the_way_is_the_unit_way_from_the_owner() {
        let way = crate::game::combat::attack::turn_to_object_way(Vec3::new(4.0, 6.0, 1.0), Vec3::new(1.0, 2.0, 1.0));
        assert!((way - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6, "{way:?}");
        let up = crate::game::combat::attack::turn_to_object_way(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 1.0));
        assert!((up - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-6, "{up:?}");
    }

    /// `Vector3::Normalized` (0x00451A30) answers +x for a way of squared length 1e-6 or less, so a goal on the owner (or within
    /// 0.001 m of it) is the way +x and `TurnToward` turns toward it: not done at once, as its 1e-6 test (0x007A521F) leaves a
    /// way of no length.
    #[test]
    fn turn_to_object_0x007a69e0_a_goal_on_the_owner_turns_toward_plus_x() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let here = Vec3::new(2.0, 3.0, 0.0);
        assert_eq!(crate::game::combat::attack::turn_to_object_way(here, here), Vec3::X);
        assert_eq!(
            crate::game::combat::attack::turn_to_object_way(here + Vec3::new(0.0, 0.0005, 0.0), here),
            Vec3::X
        );
        let mut f = Functions::new(&mut w);
        f.data = Some(&PLAIN);
        let way = crate::game::combat::attack::turn_to_object_way(here, here);
        // Facing +y: +x is a quarter turn off.
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Turning);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Done);
        assert_eq!(
            turn_toward_run(&mut f, me, here - here, Vec3::Y.to_angle()),
            TurnRun::Done
        );
    }

    /// 0x007A6AD2: the answer is `TurnToward`'s over the unit way to the goal: 1 facing it within a degree, 0 turning, -8
    /// over a degree with the effects' bit 2.
    #[test]
    fn turn_to_object_0x007a69e0_answers_what_turn_toward_answers() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        // A placeable with no crust node: its strike point is its place.
        let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 5.0, 0.0));
        let disabled = Tables { flags: 2 };
        let mut f = Functions::new(&mut w);
        f.data = Some(&disabled);
        let goal = crate::game::combat::attack::turn_goal(&f, me, target).unwrap();
        let way = crate::game::combat::attack::turn_to_object_way(goal, Vec3::ZERO);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Done);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Turning);
        assert_eq!(
            turn_toward_run(&mut f, held, way, Vec3::X.to_angle()),
            TurnRun::Disabled
        );
    }

    /// `TurnToPoint` (0x007A6AF0): the way handed to `TurnToward` is vector 0 less the owner's place (`SUBPS` at 0x007A6B5B),
    /// made unit by `Vector3::Normalized` (0x007A6B64) with its z kept, so a point above the owner shortens its level part.
    #[test]
    fn turn_to_point_0x007a6af0_the_way_is_the_unit_way_from_the_owner() {
        let way = crate::game::combat::attack::turn_to_point_way(Vec3::new(4.0, 6.0, 1.0), Vec3::new(1.0, 2.0, 1.0));
        assert!((way - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6, "{way:?}");
        let far = crate::game::combat::attack::turn_to_point_way(Vec3::new(31.0, 42.0, 1.0), Vec3::new(1.0, 2.0, 1.0));
        assert!((far - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6, "{far:?}");
        let slant = crate::game::combat::attack::turn_to_point_way(Vec3::new(4.0, 2.0, 5.0), Vec3::new(1.0, 2.0, 1.0));
        assert!((slant - Vec3::new(0.6, 0.0, 0.8)).length() < 1e-6, "{slant:?}");
    }

    /// `TurnToPoint` (0x007A6AF0): a point on the owner, or within 0.001 m of it, is the way +x (`Normalized`'s answer for a
    /// squared length of 1e-6 or less), and `TurnToward` turns toward it rather than being done at once as it is for a way
    /// of no length (0x007A521F).
    #[test]
    fn turn_to_point_0x007a6af0_a_point_on_the_owner_turns_toward_plus_x() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let here = Vec3::new(2.0, 3.0, 0.0);
        assert_eq!(crate::game::combat::attack::turn_to_point_way(here, here), Vec3::X);
        assert_eq!(
            crate::game::combat::attack::turn_to_point_way(here + Vec3::new(0.0005, 0.0, 0.0005), here),
            Vec3::X
        );
        let mut f = Functions::new(&mut w);
        f.data = Some(&PLAIN);
        let way = crate::game::combat::attack::turn_to_point_way(here, here);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Turning);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Done);
    }

    /// `TurnToPoint` (0x007A6AF0) answers what `TurnToward` (the call at 0x007A6B79) answers over the unit way to its point:
    /// done facing it within a degree, turning over one, -8 over one with the effects' bit 2.
    #[test]
    fn turn_to_point_0x007a6af0_answers_what_turn_toward_answers() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        let disabled = Tables { flags: 2 };
        let mut f = Functions::new(&mut w);
        f.data = Some(&disabled);
        let way = crate::game::combat::attack::turn_to_point_way(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Done);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Turning);
        assert_eq!(
            turn_toward_run(&mut f, held, way, Vec3::X.to_angle()),
            TurnRun::Disabled
        );
    }

    /// `CSSubActionHandler::Swing` (0x007A87C0) tests its attacker on every run, the waits after the first too: no creature
    /// (0x007A880B) or dead (0x007A8820) is -1, the effects' bit 4 (0x007A8830) -8; so a swing whose attacker is disabled mid-clip
    /// ends there, its later blows never landing.
    #[test]
    fn swing_retests_its_attacker_every_run() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        let disabled = Tables { flags: 4 };
        let ask = |w: &mut World, c: u32| {
            let mut f = Functions::new(w);
            f.data = Some(&disabled);
            swing_run_failure(&f, c)
        };
        assert_eq!(ask(&mut w, me), None);
        assert_eq!(ask(&mut w, held), Some(-8));
        assert_eq!(ask(&mut w, chest), Some(-1));
        set_health(&mut w, me, 0.0);
        assert_eq!(ask(&mut w, me), Some(-1));
    }

    /// `CCCreature::MeleeRingSpot` (0x006A8EE0): an attacker id naming no creature (0x006A8EFC) claims nothing. The lift of the
    /// attacker's own stamp around the claim (0x006A8F25, 0x006A8F30, 0x006A8F7D) is the host's walk grid's.
    #[test]
    fn melee_ring_spot_needs_its_attacker() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 1, Vec3::ZERO);
        /// Fixture: an id no object has.
        const NO_CREATURE: u32 = 9999;
        assert!(melee_ring_spot(&mut Functions::new(&mut w), NO_CREATURE, target, true, &|_| Some(0.0)).is_none());
    }

    /// `ForScript_ApplyEffectOnObject` (0x0065CA20): only an object whose type byte is 6 (a creature), 10 (a placeable), 12 (an area of
    /// effect) or 4 takes the effect (0x0065CAFB to 0x0065CB07); for another, an item here, it is freed and nothing is applied.
    #[test]
    fn apply_effect_on_object_0x0065ca20_drops_the_effect_for_a_target_of_another_type() {
        use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let item = w.add(crate::world::ObjectType::Item, "i", "i", area, Vec3::new(2.0, 0.0, 0.0));
        let apply = |w: &mut World, target: u32| {
            let id = w.keep(crate::world::EngineData::Effect(crate::game::effects::EffectData {
                kind: 1000,
                ..Default::default()
            }));
            let effect = E(crate::scripting::value::Engine { kind: 0x13, id });
            // The duration type, the effect, the target, the duration, the creator, the ability.
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[Int(1), effect, Object(target), Float(0.0), Object(hero), Int(0)],
            );
        };
        apply(&mut w, item);
        assert!(w.get(item).unwrap().effects.is_empty());
        apply(&mut w, c);
        assert!(
            w.get(c).unwrap().effects.iter().any(|e| e.kind == 1000),
            "a creature takes it"
        );
    }

    /// `ForScript_SetTacticPresetID` (0x007ADB40): it stores the preset index and type (0x007ADCB4) and writes no dirty flag (+0xE4): a
    /// creature whose tactics were changed since the last load stays dirty.
    #[test]
    fn set_tactic_preset_id_0x007adb40_leaves_the_dirty_flag_as_it_was() {
        use crate::scripting::value::Value::Int;
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::restore_follower_state(&mut w, c, 1);
        call(
            &mut w,
            hero,
            ADD_TACTIC_PRESET_ID,
            &[crate::scripting::value::Value::Object(c), Int(7)],
        );
        w.get_mut(c).unwrap().creature.tactic_dirty = true;
        call(
            &mut w,
            hero,
            SET_TACTIC_PRESET_ID,
            &[crate::scripting::value::Value::Object(c), Int(7)],
        );
        let data = &w.get(c).unwrap().creature;
        assert_eq!(data.tactic_preset_type, 2);
        assert!(data.tactic_dirty, "no write to +0xE4");
    }

    /// `PartyTactics` ctor 0x007B1120 (0x007B1247: Dirty built as 0) and `PartyTactics::Load` 0x007AFBF0 (0x007AFDE0: the saved
    /// custom lists fill the three slots the object has): a new party member's tactics are not dirty, and a save's custom lists
    /// neither add slots nor remove them.
    #[test]
    fn party_tactics_ctor_0x007b1247_is_clean_and_load_0x007afde0_keeps_three_custom_slots() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::restore_follower_state(&mut w, c, 1);
        let fresh = crate::game::combat::tactics::tactics_of(&w, c).expect("a follower has tactics");
        assert!(!fresh.dirty, "Dirty 0 at 0x007B1247");
        assert_eq!(fresh.custom.len(), 3);
        for lists in [0, 2, 5] {
            let mut t = fresh.clone();
            t.custom = vec![Vec::new(); lists];
            assert!(crate::game::combat::tactics::restore_tactics(&mut w, c, t));
            assert_eq!(
                crate::game::combat::tactics::tactics_of(&w, c).unwrap().custom.len(),
                3,
                "{lists} saved lists"
            );
        }
    }

    /// `CSSubActionHandler::AimWait` (0x007A2410) with no object to aim at: the aim goes on at the sub-action's point only where
    /// `Combat::LineOfSightToPoint` (0x0067C700, called at 0x007A252D) sees it, else -1 (0x007A2537), whatever the facing. The ray
    /// it casts has both ends raised by 1.8 (0x0067C73A) and ignores no object; a shooter in no area (0x0067C713) never sees.
    #[test]
    fn aim_wait_0x007a2410_fails_an_unseen_point() {
        let (mut w, area) = world();
        let shooter = creature(&mut w, area, 0, Vec3::ZERO);
        let point = Vec3::new(0.0, 5.0, 0.0);
        let run = |w: &World, sees: bool| {
            aim_wait_failure(
                w,
                shooter,
                OBJECT_INVALID,
                Some(point),
                Vec3::Y,
                || true,
                |ray| {
                    assert_eq!(ray.from, Vec3::new(0.0, 0.0, 1.8));
                    assert_eq!(ray.to, Vec3::new(0.0, 5.0, 1.8));
                    sees
                },
            )
        };
        assert_eq!(run(&w, true), None, "a point seen, within the cone");
        assert_eq!(run(&w, false), Some(FAILED), "a point not seen");
        // Out of any area the sight is false without a ray cast.
        w.get_mut(shooter).unwrap().area = OBJECT_INVALID;
        let unseen = aim_wait_failure(
            &w,
            shooter,
            OBJECT_INVALID,
            Some(point),
            Vec3::Y,
            || true,
            |_| panic!("no ray"),
        );
        assert_eq!(unseen, Some(FAILED));
    }

    /// `CSSubActionHandler::AimWait` (0x007A2410) with no object and no point kept: `CDataArrays::GetVector` answers
    /// the zero vector, which `ShotPending` (0x007A6490) gives an attack's aim, so the line of sight is asked of the origin (not
    /// skipped), from the shooter, both ends raised 1.8.
    #[test]
    fn aim_wait_0x007a2410_tests_the_origin_where_no_point_is_kept() {
        let (mut w, area) = world();
        let shooter = creature(&mut w, area, 0, Vec3::new(0.0, 5.0, 0.0));
        let got = aim_wait_failure(
            &w,
            shooter,
            OBJECT_INVALID,
            None,
            -Vec3::Y,
            || true,
            |ray| {
                assert_eq!(ray.to, Vec3::new(0.0, 0.0, 1.8));
                false
            },
        );
        assert_eq!(got, Some(FAILED));
    }

    // An area of effect and the creatures in it: what a creature's placing does to the areas of effect attached to it (`CCCreature::ReattachAreasOfEffect` 0x006B3070).
    mod aoe {
        use crate::math::Vec3;
        use crate::scripting::commands::GET_CREATURES_IN_AOE;
        use crate::test_support::{creature, set_health, world};
        use crate::{
            game::combat::aoe::AoeData,
            scripting::functions::Functions,
            world::{ObjectType, World},
        };

        /// An owner at the origin with a spherical area of effect of its own attached at `[0, 0, 0]`, the owner then standing at 10.
        fn owner_with_area_of_effect() -> (World, u32, u32) {
            let (mut w, area) = world();
            let owner = creature(&mut w, area, 0, Vec3::ZERO);
            set_health(&mut w, owner, 10.0);
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData {
                shape: b'S',
                radius: 3.0,
                owner,
                ..AoeData::default()
            });
            w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
            (w, owner, aoe)
        }

        /// 0x006B3070: the attached areas of effect are carried to the creature's place only for a creature that is active (slot 0x6C,
        /// 0x006B3114) and alive (slot 0x1D0, 0x006B3131); an inactive or dead one's stay where they were.
        #[test]
        fn reattach_areas_of_effect_0x006b3070_carries_only_for_an_active_living_creature() {
            let (mut w, owner, aoe) = owner_with_area_of_effect();
            w.get_mut(owner).unwrap().active = false;
            Functions::new(&mut w).carry_attached(owner);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO, "inactive");
            w.get_mut(owner).unwrap().active = true;
            set_health(&mut w, owner, 0.0);
            Functions::new(&mut w).carry_attached(owner);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO, "dead");
            set_health(&mut w, owner, 10.0);
            Functions::new(&mut w).carry_attached(owner);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        }

        /// `CCCreature::RemoveFromArea` 0x006B6E60 (slot 0xFC, reached by a script's SetLocation to another area through
        /// `CCObject::SetLocation` 0x00696FB4): the creature's barks end (CALL 0x006B6E81), its movement path is cleared (CALL
        /// 0x006B6E93), and slot 0xFC of each area of effect it holds (CALL EAX at 0x006B6F32, `CCAreaOfEffectObject::RemoveFromArea`
        /// 0x007E5670) sends EXIT to the creatures listed in it and inside. A creature of no party goes through all of it.
        #[test]
        fn remove_from_area_0x006b6e60_ends_barks_clears_the_path_and_removes_its_areas_of_effect() {
            use crate::conversation::BarkClear;
            /// Fixture: the health of the creature inside the area of effect, any above 0.
            const HEALTH: f32 = 10.0;
            let (mut w, owner, aoe) = owner_with_area_of_effect();
            let area = w.get(aoe).unwrap().area;
            let inside = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            set_health(&mut w, inside, HEALTH);
            crate::game::combat::aoe::enter_regions(&mut w, inside, vec![aoe]);
            assert!(w.get(inside).unwrap().creature.regions.contains(&aoe));
            let elsewhere = w.add(
                ObjectType::Area,
                "",
                "",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            Functions::new(&mut w).set_location(owner, elsewhere, Vec3::ZERO, None);
            assert!(w.bark_clears.contains(&BarkClear::of(owner, true)));
            assert_eq!(w.path_clears, [owner]);
            // CALL 0x006B6F52: `ResetRootMotion` (0x006A2150), the host's to carry out for the creature.
            assert_eq!(
                w.sync_requests,
                [crate::animation::sync_align::SyncRequest::ResetRootMotion(owner)]
            );
            assert!(
                !w.get(inside).unwrap().creature.regions.contains(&aoe),
                "the creature inside the area of effect is taken off its list, with EXIT"
            );
        }

        /// 0x007E5E90 `CCAreaOfEffectObject::GetCreaturesInside` walks the area's +0x680 list by index: the creatures in the
        /// order they joined the area (0x00682420 pushes), not in id order; one that left and came back is last.
        #[test]
        fn get_creatures_inside_0x007e5e90_lists_in_the_order_the_creatures_joined_the_area() {
            use crate::scripting::value::Value;
            let (mut w, area) = world();
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData {
                shape: b'S',
                radius: 3.0,
                ..AoeData::default()
            });
            let first = creature(&mut w, area, 0, Vec3::ZERO);
            let second = creature(&mut w, area, 0, Vec3::ZERO);
            let elsewhere = w.add(
                ObjectType::Area,
                "",
                "",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            crate::world::add_to_object_lists(&mut w, first, elsewhere);
            crate::world::add_to_object_lists(&mut w, first, area);
            for c in [first, second] {
                crate::game::combat::aoe::enter_regions(&mut w, c, vec![aoe]);
            }
            let inside = crate::test_support::call(&mut w, first, GET_CREATURES_IN_AOE, &[Value::Object(aoe)]);
            assert_eq!(
                inside,
                [Value::array(0x43, vec![Value::Object(second), Value::Object(first)])]
            );
        }

        /// 0x006969F0 `CCObject::MoveLinkedObjects`, called by `OnPositionChanged` at 0x00697AE3 for any position change:
        /// an attached area of effect follows a creature that walked, active or not, with no jump or area change.
        #[test]
        fn move_linked_objects_0x006969f0_carries_attached_with_every_position_change() {
            let (mut w, owner, aoe) = owner_with_area_of_effect();
            w.get_mut(owner).unwrap().active = false;
            crate::game::combat::aoe::creatures_moved(&mut w);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        }
    }

    /// `EffectsManager::ApplyAreaOfEffect` (0x007A0230, 0x007A04BA): the effect's creator stays on the area of effect when no
    /// object has that id (a caster since destroyed); only a creator found that is not a CCObject (an area) is reset to -1.
    #[test]
    fn apply_area_of_effect_0x007a0230_keeps_a_creator_no_object_has() {
        use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let apply = |w: &mut World, creator: u32| {
            let id = w.keep(crate::world::EngineData::Effect(crate::game::effects::EffectData {
                kind: 5,
                creator,
                ..Default::default()
            }));
            let effect = E(crate::scripting::value::Engine { kind: 0x13, id });
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[Int(1), effect, Object(c), Float(0.0), Object(creator), Int(0)],
            );
            let ids = w.ids();
            ids.into_iter()
                .find_map(|i| w.get(i).and_then(|o| o.aoe.as_ref()).map(|a| a.creator))
                .expect("an area of effect was made")
        };
        let gone = 0x7ffe_0001;
        assert_eq!(apply(&mut w, gone), gone, "no such object: the id stays");
    }

    /// `Commands::AttackEnd` (0x00746B30): the pause is played only for a ranged weapon's attacker and only when the command's status
    /// is not successful (the handler's +0x50 is 1).
    #[test]
    fn attack_end_pauses_a_ranged_attacker_unless_it_succeeded() {
        assert!(attack_end(FAILED, true));
        assert!(attack_end(TURN_DISABLED, true));
        assert!(!attack_end(SUCCESSFUL, true), "status 1 skips the pause");
        assert!(!attack_end(FAILED, false), "a melee attacker plays nothing");
    }

    /// `ScriptCommand::SETMAXHEALTH` 0x0065A330 on a creature is `CCCreature::SetHealth` 0x006AB5B0: the health property's own `SetCurrent`
    /// (slot +0x2C, 0x0079C8D0), not `CCCreatureStats::SetCurrent` 0x0071B320, so `NotifyPropertyChanged` does not run and a health set to
    /// 0 is no death (no death effect); `SetCreatureProperty` (0x00669890), which does notify with its flag 1, kills.
    #[test]
    fn set_max_health_0x0065a330_does_not_notify_a_health_change_as_set_creature_property_does() {
        use crate::scripting::commands::{SET_CREATURE_PROPERTY, SET_MAX_HEALTH};
        use crate::scripting::value::Value::{Float, Int, Object};
        /// Fixture: `PROPERTY_VALUE_CURRENT`, the value kind of a depletable's current.
        const CURRENT: i32 = 3;
        /// Fixture: health before.
        const HEALTH_BEFORE: f32 = 25.0;
        const QUIET_AT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: killed at.
        const KILLED_AT: Vec3 = Vec3::new(2.0, 0.0, 0.0);
        let (mut w, area) = world();
        let hero = w.hero();
        let quiet = creature(&mut w, area, 0, QUIET_AT);
        set_health(&mut w, quiet, HEALTH_BEFORE);
        call(&mut w, hero, SET_MAX_HEALTH, &[Object(quiet), Int(0)]);
        assert_eq!(w.health_of(quiet), 0);
        assert!(
            w.get(quiet).unwrap().effects.is_empty(),
            "no OnHealthChanged: no death effect"
        );
        let killed = creature(&mut w, area, 0, KILLED_AT);
        set_health(&mut w, killed, HEALTH_BEFORE);
        call(
            &mut w,
            hero,
            SET_CREATURE_PROPERTY,
            &[
                Object(killed),
                Int(crate::game::combat::HEALTH),
                Float(0.0),
                Int(CURRENT),
            ],
        );
        assert_eq!(w.health_of(killed), 0);
        assert!(
            !w.get(killed).unwrap().effects.is_empty(),
            "SetCreatureProperty notifies: the death effect"
        );
    }

    /// `CCCreature::FindDeathblowSyncPlacement` 0x006A3780: the spot is the target's position plus `Distance` along its orientation turned
    /// by `FromYawPitchRoll(-AngleTarg, 0, 0)` (0x006A37A5), the engine's quaternion turn: AngleTarg 90 puts a target looking along +y's spot
    /// along +x, and a spot over 1.5 m from the attacker (`s_deathblowSyncMaxDistance`, 0x00C02208) is none.
    #[test]
    fn find_deathblow_sync_placement_0x006a3780_turns_the_orientation_by_minus_angle_targ() {
        use crate::game::combat::attack::{SyncRow, deathblow_position};
        use crate::math::Quat;
        /// Fixture: angle targ.
        const ANGLE_TARG: f32 = 90.0;
        /// Fixture: tolerance.
        const TOLERANCE: f32 = 1e-5;
        /// Fixture: attacker radius.
        const ATTACKER_RADIUS: f32 = 0.5;
        const EAST: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        const WEST: Vec3 = Vec3::new(-1.0, 0.0, 0.0);
        const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);
        let row = SyncRow {
            percentage: 1.0,
            distance: 1.0,
            angle_targ: ANGLE_TARG,
        };
        let rows = [Some(row), None, None, None, None];
        let expected = Quat::from_yaw_pitch_roll(-ANGLE_TARG, 0.0, 0.0).rotate(NORTH);
        assert!(
            (expected.x - 1.0).abs() < TOLERANCE && expected.y.abs() < TOLERANCE,
            "{expected:?}"
        );
        assert_eq!(deathblow_position(EAST, ATTACKER_RADIUS, Vec3::ZERO, NORTH, rows), 1);
        assert_eq!(deathblow_position(WEST, ATTACKER_RADIUS, Vec3::ZERO, NORTH, rows), 0);
    }

    /// A dual wielder's off-hand swing (its swing record's off hand alone attacking) lands at its clip's "|Left" impact with the
    /// off hand's result: `CCCreature::OnAnimEventAttackImpact` (0x006A6230) raises the off-hand record for an event whose
    /// string has "Left", the main hand's otherwise. The impacts are the events of the clip played (mh_c.dw_atk_v3.evt's event 1
    /// at 0.7 s says "|Left"), not those of another arrangement's clip for the same row, whose plain impact would raise the
    /// main hand's empty record and strike nothing (#429: Daveth's drawn off-hand swings).
    #[test]
    fn an_off_hand_swing_strikes_with_its_off_hand_at_its_clips_left_impact() {
        use crate::game::swing::{SwingEvents, swing_impacts};
        /// Fixture: the result of the off hand's roll, a hit (COMBAT_RESULT_HIT).
        const HIT: i32 = 1;
        /// Fixture: the swing's target.
        const TARGET: u32 = 7;
        /// Fixture: the impact event of mh_c.dw_atk_v3.evt (id 1, 0.7 s, "|Left").
        const DW_LEFT_IMPACT: (u32, f64, &str) = (1, 0.7, "|Left");
        let swing = crate::game::combat::attack::Swing {
            hands: [
                crate::game::combat::attack::Hand::default(),
                crate::game::combat::attack::Hand {
                    result: HIT,
                    target: TARGET,
                    effect: 0,
                },
            ],
            duration: None,
            aim_loop: None,
            left: true,
        };
        let events = SwingEvents::of([DW_LEFT_IMPACT]);
        let impacts = swing_impacts(Some(&events), 0.0, 1.0, 1.0);
        assert_eq!(impacts.len(), 1);
        let blow = swing.of_hand(impacts[0].hand.expect("an impact of its clip names its hand"));
        assert_eq!(blow.hands[1].result, HIT, "the off hand's record strikes");
        assert_eq!(blow.hands[0].result, 0);
    }

    /// `CCCreature::SwingIsMainHand` (0x0069E690): a string with "|Left" anywhere in it (0x00B0F2EC, `Find` at 0x0069E6E3
    /// not -1) is not the main hand's.
    #[test]
    fn swing_is_main_hand_0x0069e690_is_false_with_bar_left() {
        assert!(!crate::game::combat::attack::swing_is_main_hand(
            crate::game::combat::attack::LEFT_SWING
        ));
        assert!(!crate::game::combat::attack::swing_is_main_hand("|Left"));
        assert!(!crate::game::combat::attack::swing_is_main_hand("|PlayHit|Left"));
        assert!(!crate::game::combat::attack::swing_is_main_hand("x|Leftover"));
    }

    /// `CCCreature::SwingIsMainHand` (0x0069E690): a string without "|Left" (`Find` -1, SETZ at 0x0069E6EF) is the main
    /// hand's, "Left" with no bar and the empty string among them.
    #[test]
    fn swing_is_main_hand_0x0069e690_is_true_without_bar_left() {
        for text in ["", " ", "|PlayHit", "Left", "LeftHand", "| Left"] {
            assert!(crate::game::combat::attack::swing_is_main_hand(text), "{text:?}");
        }
    }

    /// `CCCreature::SwingIsMainHand` (0x0069E690): `ECString::Find` (0x004C0FB0) matches case and all, so "|left" and
    /// "|LEFT" are the main hand's.
    #[test]
    fn swing_is_main_hand_0x0069e690_matches_case() {
        assert!(crate::game::combat::attack::swing_is_main_hand("|left"));
        assert!(crate::game::combat::attack::swing_is_main_hand("|LEFT"));
    }

    /// `RaiseAttackImpact` (0x006A6080) takes the on-hit weapon by `SwingIsMainHand` of the impact event (0x006A61A1, slot 1 for
    /// false), not by the hand `OnAnimEventAttackImpact` (0x006A6230) picks with "Left": an event "Left" with no bar raises the
    /// off hand's record yet strikes with the main hand's item; "|Left" with the off hand's; a plain one with the main hand's.
    #[test]
    fn swing_is_main_hand_0x0069e690_picks_the_on_hit_weapon_apart_from_the_hand() {
        use crate::game::swing::{SwingEvents, swing_impacts};
        let events = SwingEvents::of([(1, 0.2, "Left"), (1, 0.4, "|Left"), (1, 0.6, "")]);
        let impacts = swing_impacts(Some(&events), 0.0, 1.0, 1.0);
        let got: Vec<(Option<usize>, bool)> = impacts.iter().map(|i| (i.hand, i.main_hand)).collect();
        assert_eq!(got, [(Some(1), true), (Some(1), false), (Some(0), true)]);
        // A clip whose events cannot be read strikes once, the main hand's.
        let unread = swing_impacts(None, 0.0, 1.0, 1.0);
        assert!(unread[0].main_hand);
    }

    /// A swing whose two hands both attack, main hand result 1 and off hand result 2, at target 7.
    fn both_hands() -> Swing {
        Swing {
            hands: [
                Hand {
                    result: 1,
                    target: 7,
                    effect: 3,
                },
                Hand {
                    result: 2,
                    target: 7,
                    effect: 4,
                },
            ],
            ..Swing::default()
        }
    }

    /// `CCCreature::OnAnimEventAttackImpact` 0x006A6230: "Left" anywhere in the event's string (`ECString::Find` from 0 not
    /// -1, 0x006A6292) raises the off hand's record (0x006A0170) alone.
    #[test]
    fn on_anim_event_attack_impact_0x006a6230_left_raises_the_off_hands_record() {
        for text in ["Left", "|Left", "dw Left swing", "xLeftx"] {
            assert_eq!(impact_hand(text), 1, "{text:?}");
            let blow = both_hands().of_hand(impact_hand(text));
            assert_eq!((blow.hands[0].result, blow.hands[1].result), (0, 2), "{text:?}");
        }
    }

    /// An event without "Left" raises the main hand's record (0x006A0160) alone.
    #[test]
    fn on_anim_event_attack_impact_0x006a6230_without_left_raises_the_main_hands_record() {
        for text in ["", "Right", "|Lef", "impact"] {
            assert_eq!(impact_hand(text), 0, "{text:?}");
            let blow = both_hands().of_hand(impact_hand(text));
            assert_eq!((blow.hands[0].result, blow.hands[1].result), (1, 0), "{text:?}");
        }
    }

    /// The find is case-sensitive: "left" and "LEFT" are not "Left", the main hand's.
    #[test]
    fn on_anim_event_attack_impact_0x006a6230_the_find_is_case_sensitive() {
        assert_eq!(impact_hand("left"), 0);
        assert_eq!(impact_hand("|left"), 0);
        assert_eq!(impact_hand("LEFT"), 0);
    }

    /// The hand ("Left", 0x006A6230) and the on-hit weapon ([`LEFT_SWING`], `SwingIsMainHand` 0x0069E690 from
    /// `RaiseAttackImpact`) are two tests: "Left" without the bar raises the off hand's record with the main hand's weapon;
    /// "|Left" the off hand's record with the off hand's weapon.
    #[test]
    fn on_anim_event_attack_impact_0x006a6230_picks_the_hand_apart_from_the_weapon() {
        assert_eq!((impact_hand("Left"), swing_is_main_hand("Left")), (1, true));
        assert_eq!((impact_hand(LEFT_SWING), swing_is_main_hand(LEFT_SWING)), (1, false));
        assert_eq!((impact_hand(""), swing_is_main_hand("")), (0, true));
        let events = crate::game::swing::SwingEvents::of([(1, 0.2, "Left"), (1, 0.4, LEFT_SWING)]);
        let impacts = crate::game::swing::swing_impacts(Some(&events), 0.0, 1.0, 1.0);
        let got: Vec<_> = impacts.iter().map(|i| (i.hand, i.main_hand)).collect();
        assert_eq!(got, [(Some(1), true), (Some(1), false)]);
    }

    /// The picked hand's own record strikes: a creature with nothing in its off hand (result 0 there) raises nothing at a
    /// "|Left" impact, though its main hand attacks; the main hand's empty record likewise at a plain one.
    #[test]
    fn on_anim_event_attack_impact_0x006a6230_an_empty_picked_record_raises_nothing() {
        let mut main_only = both_hands();
        main_only.hands[1] = Hand::default();
        let blow = main_only.of_hand(impact_hand(LEFT_SWING));
        assert!(blow.hands.iter().all(|h| h.result == 0), "{blow:?}");
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let attacker = world.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        world.take_due_events_for_test();
        attack_impact(&mut world, attacker, 7, &blow);
        assert_eq!(world.waiting(), 0);
        let mut off_only = both_hands();
        off_only.hands[0] = Hand::default();
        let blow = off_only.of_hand(impact_hand(""));
        attack_impact(&mut world, attacker, 7, &blow);
        assert_eq!(world.waiting(), 0);
    }
}

#[cfg(test)]
mod sight_tests {
    use super::*;
    use crate::scripting::commands::CHECK_LINE_OF_SIGHT_OBJECT;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::scripting::{functions::Functions, value::OBJECT_INVALID};
    use crate::test_support::{call, creature, world};
    use crate::world::{ObjectType, World, doors};

    /// What `CCArea::LineOfSight`'s closest hit does to the sight (0x0067C3F0): a shape that is not a placeable's, the level's,
    /// blocks (0x0067C4B2); a placeable's lets it through when it is the one ignored (0x0067C4BB) or does not block sight
    /// (0x0067C4D6), and blocks when no placeable is found for it (0x0067C4CB), so a script's line of sight through a shape
    /// whose owner is gone is blocked. A block copies the hit out only where the caller gave a buffer (0x0067C4E2), none here.
    #[test]
    fn line_of_sight_0x0067c3f0_blocks_on_a_hit_with_no_placeable() {
        assert!(!line_of_sight_passes(false, None, OBJECT_INVALID), "the level's shape");
        assert!(
            !line_of_sight_passes(true, None, OBJECT_INVALID),
            "a placeable's shape with its owner not found"
        );
        assert!(
            line_of_sight_passes(true, Some((7, false)), OBJECT_INVALID),
            "a see-through placeable"
        );
        assert!(!line_of_sight_passes(true, Some((7, true)), OBJECT_INVALID), "a door");
        assert!(line_of_sight_passes(true, Some((7, true)), 7), "the door ignored");
    }

    /// `CCArea::LineOfSight` (0x0067C3F0): a hit whose group bits lack 4 (0x0067C4B2 falls to the block at 0x0067C4D8) blocks
    /// whatever it is, the placeable lookup and the ignored object never asked.
    #[test]
    fn line_of_sight_0x0067c3f0_a_shape_without_bit_4_blocks() {
        assert!(!line_of_sight_passes(false, None, OBJECT_INVALID));
        assert!(
            !line_of_sight_passes(false, Some((7, false)), OBJECT_INVALID),
            "a see-through owner"
        );
        assert!(!line_of_sight_passes(false, Some((7, false)), 7), "the owner ignored");
        assert!(!line_of_sight_passes(false, Some((7, true)), 7));
    }

    /// `CCArea::LineOfSight` (0x0067C3F0): a placeable's hit whose id is the one ignored (the compare at 0x0067C4B8) lets the
    /// sight through even where that placeable blocks sight; another id does not.
    #[test]
    fn line_of_sight_0x0067c3f0_the_ignored_placeable_lets_sight_through() {
        assert!(line_of_sight_passes(true, Some((7, true)), 7));
        assert!(line_of_sight_passes(true, Some((7, false)), 7));
        assert!(!line_of_sight_passes(true, Some((7, true)), 8));
        assert!(!line_of_sight_passes(true, Some((7, true)), OBJECT_INVALID));
    }

    /// `CCArea::LineOfSight` (0x0067C3F0): a placeable's hit with no placeable found for its id (`GetPlaceableById` null,
    /// the `JZ` at 0x0067C4CB to the block) blocks, whatever object is ignored.
    #[test]
    fn line_of_sight_0x0067c3f0_a_placeable_shape_with_no_placeable_blocks() {
        assert!(!line_of_sight_passes(true, None, OBJECT_INVALID));
        assert!(!line_of_sight_passes(true, None, 7));
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): a creature in no area (slot 0xA0 null, 0x0067C713), or gone, casts no ray
    /// and does not see the point.
    #[test]
    fn line_of_sight_to_point_0x0067c700_no_area_sees_nothing() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let point = Vec3::new(3.0, 4.0, 0.0);
        assert!(point_sight_ray(&w, a, point).is_some(), "in an area");
        w.get_mut(a).unwrap().area = OBJECT_INVALID;
        assert!(point_sight_ray(&w, a, point).is_none(), "in no area");
        assert!(point_sight_ray(&w, 9999, point).is_none(), "no such object");
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): the ray runs from the creature's place to the point, each raised by 1.8
    /// (the float at 0x00AFEBA0, both raises of 0x0067C610).
    #[test]
    fn line_of_sight_to_point_0x0067c700_raises_both_ends_by_1_8() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        let ray = point_sight_ray(&w, a, Vec3::new(5.0, 6.0, -1.0)).unwrap();
        assert_eq!(
            ray.from,
            Vec3::new(1.0, 2.0, 3.0 + crate::game::combat::perception::EYE_HEIGHT)
        );
        assert_eq!(
            ray.to,
            Vec3::new(5.0, 6.0, -1.0 + crate::game::combat::perception::EYE_HEIGHT)
        );
        assert_eq!(crate::game::combat::perception::EYE_HEIGHT, 1.8);
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): the ray's mask is 0x24 (0x0067C723), and every caller ignores nothing (-1).
    #[test]
    fn line_of_sight_to_point_0x0067c700_casts_under_0x24_ignoring_nothing() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let ray = point_sight_ray(&w, a, Vec3::new(0.0, 5.0, 0.0)).unwrap();
        assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
        assert_eq!(ray.mask, 0x24);
        assert_eq!(NO_IGNORE, u32::MAX, "the -1 of 0x007A252D");
    }

    /// `Combat::LineOfSightToPoint` (0x0067C700): the unraised point is the end `LineOfSightRaised` (0x0067C610) lets a hit
    /// near through.
    #[test]
    fn line_of_sight_to_point_0x0067c700_measures_from_the_unraised_point() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let point = Vec3::new(2.0, 0.0, 0.5);
        let ray = point_sight_ray(&w, a, point).unwrap();
        assert_eq!(ray.end, point);
        assert_ne!(ray.end, ray.to);
    }

    /// `CCArea::LineOfSightRaised` (0x0067C610): only z is raised (the FADDs at 0x0067C64E and 0x0067C67D on from[2] and
    /// to[2]); x and y go to `CCArea::LineOfSight` as given, and the unraised point is kept for the near-end test.
    #[test]
    fn line_of_sight_raised_0x0067c610_raises_z_alone_at_each_end() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(3.0, -4.0, 2.0));
        let point = Vec3::new(-7.0, 9.0, 1.0);
        let ray = point_sight_ray(&w, a, point).unwrap();
        assert_eq!((ray.from.x, ray.from.y), (3.0, -4.0));
        assert_eq!((ray.to.x, ray.to.y), (-7.0, 9.0));
        assert_eq!(ray.from.z, 2.0 + crate::game::combat::perception::EYE_HEIGHT);
        assert_eq!(ray.to.z, 1.0 + crate::game::combat::perception::EYE_HEIGHT);
        assert_eq!(ray.end, point);
    }

    /// 0x0067C6DE / 0x0067C6EB: the line of sight's own answer is ORed in, so a sight that passes is seen wherever its hit
    /// lies, near the end or far from it.
    #[test]
    fn line_of_sight_raised_0x0067c610_is_seen_where_the_line_of_sight_passes() {
        let end = Vec3::new(1.0, 2.0, 3.0);
        assert!(line_of_sight_raised(true, end, end));
        assert!(line_of_sight_raised(true, Vec3::new(50.0, -20.0, 7.0), end));
        assert!(line_of_sight_raised(true, Vec3::ZERO, end));
    }

    /// 0x0067C6CC-0x0067C6D9: a blocking hit strictly within `RAISED_END_REACH` of the unraised end lets the sight through.
    #[test]
    fn line_of_sight_raised_0x0067c610_lets_a_hit_just_short_of_the_end_through() {
        let end = Vec3::new(1.0, 2.0, 3.0);
        assert!(line_of_sight_raised(false, end, end));
        assert!(line_of_sight_raised(false, Vec3::new(1.05, 2.0, 3.0), end));
        assert!(line_of_sight_raised(false, Vec3::new(1.0, 2.0, 2.91), end));
        assert!(
            line_of_sight_raised(false, Vec3::new(1.05, 2.05, 3.05), end),
            "√0.0075 ≈ 0.087"
        );
        let short = f32::from_bits((RAISED_END_REACH as f32).to_bits() - 1);
        assert!(
            line_of_sight_raised(false, Vec3::new(short, 0.0, 0.0), Vec3::ZERO),
            "the float next below the reach"
        );
    }

    /// The blocking answer of `CCArea::LineOfSight` (0x0067C3F0) is what the near-end test overrides (BL at 0x0067C6A1):
    /// a door far from the end blocks unless it is the object ignored, and a door at the end is seen through either way.
    #[test]
    fn line_of_sight_raised_0x0067c610_overrides_only_a_block_of_line_of_sight() {
        let end = Vec3::new(4.0, 0.0, 0.0);
        let far = Vec3::new(2.0, 0.0, 1.8);
        let door = Some((7, true));
        assert!(!line_of_sight_raised(line_of_sight_passes(true, door, 9), far, end));
        assert!(line_of_sight_raised(line_of_sight_passes(true, door, 7), far, end));
        assert!(line_of_sight_raised(line_of_sight_passes(true, door, 9), end, end));
        assert!(!line_of_sight_raised(line_of_sight_passes(false, None, 9), far, end));
    }

    /// The `JP` to 0x0067C6E8 for equal or greater: a blocking hit at `RAISED_END_REACH` or farther from the end blocks.
    #[test]
    fn line_of_sight_raised_0x0067c610_blocks_a_hit_at_or_past_the_reach() {
        let reach = RAISED_END_REACH as f32;
        let end = Vec3::ZERO;
        assert!(
            !line_of_sight_raised(false, Vec3::new(reach, 0.0, 0.0), end),
            "exactly the reach"
        );
        assert!(!line_of_sight_raised(false, Vec3::new(0.0, 0.2, 0.0), end));
        assert!(
            !line_of_sight_raised(false, Vec3::new(0.06, 0.06, 0.06), end),
            "√0.0108 ≈ 0.104"
        );
        assert!(!line_of_sight_raised(false, Vec3::new(10.0, 0.0, 0.0), end));
    }

    /// The SUBPS at 0x0067C691 is of the unraised `to` and the length takes all three axes: a hit at the raised end,
    /// `EYE_HEIGHT` above the point, is far from it and blocks; a hit 0.15 off in x alone blocks too.
    #[test]
    fn line_of_sight_raised_0x0067c610_measures_in_three_axes_from_the_unraised_end() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let ray = point_sight_ray(&w, a, Vec3::new(4.0, 0.0, 0.0)).unwrap();
        assert!(!line_of_sight_raised(false, ray.to, ray.end));
        assert!(line_of_sight_raised(false, ray.end, ray.end));
        assert!(!line_of_sight_raised(
            false,
            ray.end + Vec3::new(0.15, 0.0, 0.0),
            ray.end
        ));
        assert!(!line_of_sight_raised(
            false,
            ray.end + Vec3::new(0.0, 0.0, 0.15),
            ray.end
        ));
    }

    /// The unordered compare of a NaN sets C0, C2 and C3 and the `JP` at 0x0067C6D7 is taken: a NaN distance is not within
    /// reach, and the line of sight's own answer stands.
    #[test]
    fn line_of_sight_raised_0x0067c610_takes_a_nan_distance_as_out_of_reach() {
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        assert!(!line_of_sight_raised(false, nan, Vec3::ZERO));
        assert!(line_of_sight_raised(true, nan, Vec3::ZERO));
    }

    /// `CCPlaceable::BlocksSight` (0x0067A670): a door, BaseType 1, blocks sight (0x0067A676).
    #[test]
    fn blocks_sight_0x0067a670_a_door_blocks() {
        assert!(placeable_blocks_sight(Some(SIGHT_BLOCKING_DOOR)));
        assert!(placeable_blocks_sight(Some(1)));
    }

    /// `CCPlaceable::BlocksSight` (0x0067A670): BaseType 8 blocks sight (0x0067A67A).
    #[test]
    fn blocks_sight_0x0067a670_base_type_8_blocks() {
        assert!(placeable_blocks_sight(Some(SIGHT_BLOCKING_BASE_TYPE)));
        assert!(placeable_blocks_sight(Some(8)));
    }

    /// `CCPlaceable::BlocksSight` (0x0067A670): any other BaseType lets sight through (0x0067A67E), as does a placeable whose
    /// appearance has no row (no base type).
    #[test]
    fn blocks_sight_0x0067a670_other_base_types_do_not_block() {
        for t in [0, 2, 3, 4, 5, 6, 7, 9, 10, 255] {
            assert!(!placeable_blocks_sight(Some(t)), "base type {t}");
        }
        assert!(!placeable_blocks_sight(None));
    }

    /// `CCArea::LineOfSight` (0x0067C3F0) asks `BlocksSight` of the placeable it hits (0x0067C4D6): a door's shape blocks, one
    /// of BaseType 8 blocks, any other placeable's lets sight through, and an ignored door does not block.
    #[test]
    fn blocks_sight_0x0067a670_decides_line_of_sight_through_a_placeable() {
        let hit = |t: i32, ignore: u32| line_of_sight_passes(true, Some((7, placeable_blocks_sight(Some(t)))), ignore);
        assert!(!hit(1, OBJECT_INVALID), "a door");
        assert!(!hit(8, OBJECT_INVALID), "base type 8");
        assert!(hit(5, OBJECT_INVALID), "a placeable of base type 5");
        assert!(hit(1, 7), "the door ignored");
    }

    /// With no scene to cast in (0x0067C428 no scene instance, 0x0067C436 no physics scene) or no hit (0x0067C4AB), the ray is
    /// clear: CheckLineOfSightObject (46) between two creatures of one area, with no level loaded, answers TRUE.
    #[test]
    fn line_of_sight_0x0067c3f0_is_clear_with_no_scene() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(call(&mut w, a, CHECK_LINE_OF_SIGHT_OBJECT, &[O(a), O(b)]), [I(1)]);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    /// A door at `at` (BaseType 1, the `base_type` state), its local `PLC_AT_DEST_AREA_TAG` set to `tag` where given.
    fn door(w: &mut World, area: u32, at: Vec3, tag: Option<&str>) -> u32 {
        let d = w.add(ObjectType::Placeable, "door", "door", area, at);
        let o = w.get_mut(d).unwrap();
        o.state.insert("base_type", 1);
        if let Some(tag) = tag {
            o.locals.strings.insert(PLC_AT_DEST_AREA_TAG.into(), tag.into());
        }
        d
    }

    /// `Combat::LineOfSight` at a placeable (0x0067C88C taken, the branch at 0x0067C8D0): the ray runs from the attacker's place
    /// raised by its own head height to the placeable's strike point unraised (0x0067C928), that point the end a hit near which
    /// is let through, under mask 4 (0x0067C8E1, 0x0067C8EC not taken: a plain door). At a creature (0x0067C88C not taken) both
    /// ends are raised by their own heads and the mask is 0x24. So a swing at a door is not stopped by the door's own shape.
    #[test]
    fn line_of_sight_rays_to_a_placeables_strike_point_unraised() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 1.0));
        w.get_mut(me).unwrap().creature.head = Some(1.6);
        let plain = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), None);
        let ray = attack_sight_ray(&Functions::new(&mut w), me, plain).unwrap();
        assert!(close(ray.from, Vec3::new(0.0, 0.0, 2.6)), "{ray:?}");
        assert!(close(ray.to, Vec3::new(3.0, 0.0, 0.0)) && ray.end == ray.to, "{ray:?}");
        assert_eq!(ray.mask, PLACEABLE_SIGHT_MASK);
        let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
        let ray = attack_sight_ray(&Functions::new(&mut w), me, foe).unwrap();
        assert!(
            close(ray.to, Vec3::new(3.0, 0.0, DEFAULT_HEAD)) && close(ray.end, Vec3::new(3.0, 0.0, 0.0)),
            "{ray:?}"
        );
        assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
    }

    /// `Combat::LineOfSight` answers false with no area (0x0067C77D): an attacker in none has no ray.
    #[test]
    fn line_of_sight_needs_the_attackers_area() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(me).unwrap().area = OBJECT_INVALID;
        assert!(attack_sight_ray(&Functions::new(&mut w), me, foe).is_none());
    }

    /// The start's sideways shift (0x0067C7B1 not taken, a creature; 0x0067C7D7 to 0x0067C827): along the attacker's right,
    /// normalize(normalize(dir) x up), each `Vector3::Normalized` (0x00451A30) giving (1, 0, 0) for a vector too short. So with a
    /// target straight above, the shift is along +x; with the target at the same place, along -y. A start given (0x0067C789, a
    /// use spot's) is taken as it is, raised by the head alone.
    #[test]
    fn line_of_sight_shifts_a_degenerate_start_as_the_exe_normalizes() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let above = creature(&mut w, area, 1, Vec3::new(0.0, 0.0, 5.0));
        let here = creature(&mut w, area, 1, Vec3::ZERO);
        let ahead = creature(&mut w, area, 1, Vec3::new(0.0, 4.0, 0.0));
        let (a, up, same, front) = (
            w.get(me).unwrap(),
            w.get(above).unwrap(),
            w.get(here).unwrap(),
            w.get(ahead).unwrap(),
        );
        assert!(close(
            sight_ray(a, up, None, 0.5).from,
            Vec3::new(0.5, 0.0, DEFAULT_HEAD)
        ));
        assert!(close(
            sight_ray(a, same, None, 0.5).from,
            Vec3::new(0.0, -0.5, DEFAULT_HEAD)
        ));
        // Facing +y the right is +x.
        assert!(close(
            sight_ray(a, front, None, 0.35).from,
            Vec3::new(0.35, 0.0, DEFAULT_HEAD)
        ));
        let given = sight_ray(a, front, Some(Vec3::new(7.0, 8.0, 0.5)), 0.35);
        assert!(close(given.from, Vec3::new(7.0, 8.0, 0.5 + DEFAULT_HEAD)), "{given:?}");
    }

    /// `Combat::LineOfSight` (0x0067C750): a start the caller gives (0x0067C789, MeleeRingSpot's) is the ray's start as given,
    /// jumping past the sideways shift (to 0x0067C87F) whatever the shift and wherever the target, then raised by the head.
    #[test]
    fn line_of_sight_0x0067c750_takes_a_given_start_unshifted() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(me).unwrap().creature.head = Some(1.5);
        let foe = creature(&mut w, area, 1, Vec3::new(4.0, 0.0, 0.0));
        let (a, t) = (w.get(me).unwrap(), w.get(foe).unwrap());
        for shift in [0.0, 0.35, 0.5] {
            let ray = sight_ray(a, t, Some(Vec3::new(1.0, 2.0, 3.0)), shift);
            assert!(close(ray.from, Vec3::new(1.0, 2.0, 4.5)), "{shift}: {ray:?}");
        }
    }

    /// `Combat::LineOfSight` (0x0067C750) with no start: a creature attacker (slot 0x10, 0x0067C7B1 not taken) starts from its
    /// place moved by its ranged sight offset along normalize(normalize(dir) x UnitZ), the target due +x putting the shift on -y;
    /// an attacker that is no creature (0x0067C7B1 taken) starts from its place unshifted.
    #[test]
    fn line_of_sight_0x0067c750_shifts_only_a_creature_attackers_start() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::new(1.0, 1.0, 0.0));
        let foe = creature(&mut w, area, 1, Vec3::new(5.0, 1.0, 0.0));
        let trap = w.add(ObjectType::Placeable, "trap", "trap", area, Vec3::new(1.0, 1.0, 0.0));
        let (a, t, p) = (w.get(me).unwrap(), w.get(foe).unwrap(), w.get(trap).unwrap());
        let shifted = sight_ray(a, t, None, 0.5).from;
        assert!(close(shifted, Vec3::new(1.0, 0.5, DEFAULT_HEAD)), "{shifted:?}");
        let plain = sight_ray(p, t, None, 0.5).from;
        assert!(
            (plain.x - 1.0).abs() < 1e-5 && (plain.y - 1.0).abs() < 1e-5,
            "{plain:?}"
        );
    }

    /// `Combat::LineOfSight` (0x0067C750): the start is raised by the attacker's own `GetHeight(1)` (slot 0x1B0: 0x0067C8AC at a
    /// creature, 0x0067C90D at anything else), its head node's height, at either kind of target.
    #[test]
    fn line_of_sight_0x0067c750_raises_the_start_by_the_attackers_head() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 2.0));
        w.get_mut(me).unwrap().creature.head = Some(2.4);
        let foe = creature(&mut w, area, 1, Vec3::new(0.0, 3.0, 0.0));
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(0.0, 3.0, 0.0));
        let f = Functions::new(&mut w);
        for target in [foe, chest] {
            let ray = attack_sight_ray(&f, me, target).unwrap();
            assert!((ray.from.z - 4.4).abs() < 1e-5, "{ray:?}");
        }
    }

    /// `Combat::LineOfSight` at a creature (0x0067C88C not taken): the ray goes to its place raised by its own `GetHeight(1)`
    /// (0x0067C89A, not the attacker's), under mask 0x24 (0x0067C896), the unraised place the end a hit near which is let through.
    #[test]
    fn line_of_sight_0x0067c750_sees_a_creature_eye_to_eye_under_0x24() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let ogre = creature(&mut w, area, 1, Vec3::new(0.0, 4.0, 1.0));
        w.get_mut(ogre).unwrap().creature.head = Some(3.0);
        let ray = attack_sight_ray(&Functions::new(&mut w), me, ogre).unwrap();
        assert!(close(ray.to, Vec3::new(0.0, 4.0, 4.0)), "{ray:?}");
        assert_eq!(ray.end, Vec3::new(0.0, 4.0, 1.0));
        assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
        assert_eq!(CREATURE_SIGHT_MASK, 0x24);
    }

    /// `Combat::LineOfSight` (0x0067C750): the ray ignores the id its caller passes, which every caller gives as the target's
    /// (0x0053CC40 of the target before each call): QueueAimFireIfSeen (0x007A4DF3) asks the sight with the target ignored.
    #[test]
    fn line_of_sight_0x0067c750_ignores_the_target() {
        struct IgnoresOnly(u32);
        impl crate::world::game::Data for IgnoresOnly {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn attack_line_of_sight(&self, _: Vec3, _: Vec3, ignore: u32, _: Vec3, _: u32) -> Option<bool> {
                Some(ignore == self.0)
            }
        }
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
        let (data, other) = (IgnoresOnly(foe), IgnoresOnly(me));
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(crate::game::combat::ability::queue_aim_fire_if_seen(
            &f,
            me,
            foe,
            Vec3::ZERO
        ));
        f.data = Some(&other);
        assert!(!crate::game::combat::ability::queue_aim_fire_if_seen(
            &f,
            me,
            foe,
            Vec3::ZERO
        ));
    }

    /// `CCCreature::GetHeight(1)` (0x006A1A30): the argument 1 (0x006A1A69 taken) passes the appearance's height (0x006A1A63) by
    /// for the head node's height above the model's place (0x006A1AF6 found); with no model, animation base or node (0x006A1A8F,
    /// 0x006A1A9D, 0x006A1AAE, 0x006A1AF6 taken) 1.75 (0x00B0F44C). A tall creature's eye is its own, not perception's 1.8.
    #[test]
    fn get_height_one_is_the_head_node_else_one_seventy_five() {
        let (mut w, area) = world();
        let ogre = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(head_height(w.get(ogre).unwrap()), 1.75);
        w.get_mut(ogre).unwrap().creature.head = Some(2.9);
        assert_eq!(head_height(w.get(ogre).unwrap()), 2.9);
    }

    /// `CCPlaceable::HasLosMask` (0x0074D250): a placeable whose BaseType is not 1 answers false whatever its local string 12
    /// holds (0x0074D28E to 0x0074D330).
    #[test]
    fn has_los_mask_0x0074d250_is_false_for_a_placeable_not_a_door() {
        let (mut w, area) = world();
        let chest = door(&mut w, area, Vec3::ZERO, Some("lak100ar"));
        w.get_mut(chest).unwrap().state.insert("base_type", 2);
        assert!(!has_los_mask(w.get(chest).unwrap()));
        let untyped = door(&mut w, area, Vec3::ZERO, Some("lak100ar"));
        w.get_mut(untyped).unwrap().state.remove("base_type");
        assert!(!has_los_mask(w.get(untyped).unwrap()));
    }

    /// A door whose local string 12, `PLC_AT_DEST_AREA_TAG`, names an area is an area transition (0x0074D32C).
    #[test]
    fn has_los_mask_0x0074d250_is_true_for_a_door_naming_an_area() {
        let (mut w, area) = world();
        let transition = door(&mut w, area, Vec3::ZERO, Some("lak100ar"));
        assert!(has_los_mask(w.get(transition).unwrap()));
    }

    /// A door whose local string 12 is empty, or not set (GetLocalString answers empty), answers false (0x0074D2C5).
    #[test]
    fn has_los_mask_0x0074d250_is_false_for_an_empty_or_unset_tag() {
        let (mut w, area) = world();
        let empty = door(&mut w, area, Vec3::ZERO, Some(""));
        let unset = door(&mut w, area, Vec3::ZERO, None);
        assert!(!has_los_mask(w.get(empty).unwrap()));
        assert!(!has_los_mask(w.get(unset).unwrap()));
    }

    /// A door whose local string 12 is "none" in any case answers false (`EqualsNoCase` 0x0074D2EC, 0x0074D2F7); a name that
    /// only starts with it is an area.
    #[test]
    fn has_los_mask_0x0074d250_is_false_for_none_in_any_case() {
        let (mut w, area) = world();
        for tag in ["none", "NONE", "NoNe"] {
            let d = door(&mut w, area, Vec3::ZERO, Some(tag));
            assert!(!has_los_mask(w.get(d).unwrap()), "{tag}");
        }
        let d = door(&mut w, area, Vec3::ZERO, Some("nonesuch"));
        assert!(has_los_mask(w.get(d).unwrap()));
    }

    /// `Combat::LineOfSight` (0x0067C8EC) takes `HasLosMask`'s answer: the ray at an area-transition door has the creature sight
    /// mask, the ray at a door whose tag is "none" does not.
    #[test]
    fn has_los_mask_0x0074d250_widens_the_sight_ray_at_a_transition() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let transition = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), Some("lak100ar"));
        let plain = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), Some("none"));
        let f = Functions::new(&mut w);
        assert_eq!(attack_sight_ray(&f, me, transition).unwrap().mask, CREATURE_SIGHT_MASK);
        assert_ne!(attack_sight_ray(&f, me, plain).unwrap().mask, CREATURE_SIGHT_MASK);
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): a model whose crust hook 1 has a node (0x0074D5C2, 0x0074D5C6 not taken) is aimed
    /// at that node's world place, which replaces the placeable's; with none (0x0074D5AF, 0x0074D5B9, 0x0074D5C6 taken), its place.
    /// `Vector4f::NormalizedW` (called at 0x0074D5F1; `NormalizeW` 0x004D4650 against the 0.0 at 0x00B190A4) divides by any w but
    /// 0, which leaves the point.
    #[test]
    fn get_strike_point_is_crust_hook_one() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, 0.0, 0.0));
        assert!(close(
            attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap().to,
            Vec3::new(3.0, 0.0, 0.0)
        ));
        w.get_mut(lever).unwrap().creature.crust_nodes =
            vec![(4, Vec3::new(9.0, 9.0, 9.0)), (1, Vec3::new(3.0, 0.5, 1.2))];
        let ray = attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap();
        assert!(close(ray.to, Vec3::new(3.0, 0.5, 1.2)) && ray.end == ray.to, "{ray:?}");
        assert_eq!(
            doors::aim_point(Vec3::new(1.0, 1.0, 1.0), Some([2.0, 4.0, 6.0, 2.0])),
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert_eq!(
            doors::aim_point(Vec3::new(1.0, 1.0, 1.0), Some([2.0, 4.0, 6.0, 0.0])),
            Vec3::new(2.0, 4.0, 6.0)
        );
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): with no model (0x0074D5AF, 0x0074D5B9) the host has no nodes for the
    /// placeable, and its position (+0x120..+0x128, copied at 0x0074D586..0x0074D5A4) is the point.
    #[test]
    fn get_strike_point_0x0074d580_without_a_model_is_the_position() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(3.0, -2.0, 0.5));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): a model with nodes but none for crust hook 1 (slot 0x7C with 1 at 0x0074D5C2
    /// returns null, the `JZ` at 0x0074D5C6 taken) keeps the placeable's position.
    #[test]
    fn get_strike_point_0x0074d580_without_a_hook_one_node_is_the_position() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        w.get_mut(lever).unwrap().creature.crust_nodes =
            vec![(0, Vec3::new(9.0, 9.0, 9.0)), (2, Vec3::new(7.0, 7.0, 7.0))];
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(3.0, -2.0, 0.5));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): a node for crust hook 1 puts the point at its world place (slot 0x10 of
    /// (0,0,0,1), 0x0074D5C8..0x0074D5E8), written over the position by `NormalizedW` at 0x0074D5F1: it replaces the position, it
    /// is not added to it.
    #[test]
    fn get_strike_point_0x0074d580_is_the_hook_one_node_in_place_of_the_position() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        w.get_mut(lever).unwrap().creature.crust_nodes = vec![(1, Vec3::new(4.0, 1.0, 2.0))];
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(4.0, 1.0, 2.0));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580): `FindCrustHookNode(1)` (slot 0x7C at 0x0074D5C2) answers the first node of hook
    /// 1 in the model's order; another hook's nodes, before or after it, and a later hook 1 node, are not taken.
    #[test]
    fn get_strike_point_0x0074d580_takes_the_first_hook_one_node() {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::new(3.0, -2.0, 0.5));
        w.get_mut(lever).unwrap().creature.crust_nodes = vec![
            (4, Vec3::new(9.0, 9.0, 9.0)),
            (1, Vec3::new(4.0, 1.0, 2.0)),
            (1, Vec3::new(5.0, 5.0, 5.0)),
            (0, Vec3::new(6.0, 6.0, 6.0)),
        ];
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), Vec3::new(4.0, 1.0, 2.0));
    }

    /// `CCPlaceable::GetStrikePoint` (0x0074D580) → `Vector4f::NormalizedW` (0x00452EF0, `NormalizeW` 0x004D4650): the node's
    /// place is divided through by its w; a w of 0 (the 0.0 at 0x00B190A4) is taken as 1, leaving the point as it is.
    #[test]
    fn get_strike_point_0x0074d580_divides_the_node_by_its_w() {
        let at = Vec3::new(1.0, 1.0, 1.0);
        assert_eq!(
            doors::aim_point(at, Some([2.0, 4.0, 6.0, 2.0])),
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert_eq!(
            doors::aim_point(at, Some([2.0, 4.0, 6.0, 1.0])),
            Vec3::new(2.0, 4.0, 6.0)
        );
        assert_eq!(
            doors::aim_point(at, Some([2.0, 4.0, 6.0, 0.0])),
            Vec3::new(2.0, 4.0, 6.0)
        );
        assert_eq!(doors::aim_point(at, None), at);
    }
}
